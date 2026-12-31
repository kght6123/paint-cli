// filter hdr の色の計算（DESIGN.md 5 章の「paint filter hdr」の 1〜6）。絵と強さから、画素ごとの新しい色（リニア RGB）を返す。
// 範囲で混ぜて 8bit に丸めるのは adjust.rs。調整レイヤーを足すときも、この関数をそのまま使える。
use crate::box_blur::{Grid, Plane, weighted_blur};
use crate::color::srgb_to_linear_f64;
use crate::gradient::oklab_to_linear;
use crate::image::Image;
use crate::pick::linear_to_oklab;
use crate::region::MAX_MASK_PIXELS;
use std::array::from_fn;

pub const MAX_STRENGTH: u32 = 100;
pub const MIN_STRENGTH: u32 = 1;

const BASE_PIXELS: f64 = 1_499_400.0;
const GLOW_TINT: [f32; 3] = [1.05, 0.95, 0.8];
const LEVELS: usize = 4096;
const REFERENCE: [f32; 21] = [
    0.058, 0.270, 0.308, 0.356, 0.462, 0.555, 0.631, 0.677, 0.709, 0.737, 0.763, 0.793, 0.831,
    0.853, 0.862, 0.873, 0.883, 0.907, 0.933, 0.951, 1.000,
];

#[derive(Debug, Eq, PartialEq)]
pub enum HdrError {
    StrengthOutOfRange,
    TooLarge,
}

struct Source {
    alpha: Plane,
    lab: Vec<[f32; 3]>,
}

pub fn check_request(width: u32, height: u32, strength: u32) -> Result<(), HdrError> {
    if !(MIN_STRENGTH..=MAX_STRENGTH).contains(&strength) {
        return Err(HdrError::StrengthOutOfRange);
    }
    if i64::from(width) * i64::from(height) > MAX_MASK_PIXELS {
        return Err(HdrError::TooLarge);
    }

    Ok(())
}

pub fn hdr_colors(image: &Image, strength: u32) -> Result<Vec<[f32; 3]>, HdrError> {
    check_request(image.width(), image.height(), strength)?;

    Ok(compute(image, strength))
}

fn compute(image: &Image, strength: u32) -> Vec<[f32; 3]> {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let grid = Grid { height, width };
    let z = libm::sqrt((width * height) as f64 / BASE_PIXELS);
    let source = read_source(image);
    let tone = tone_lightness(&source);
    let contrast = local_contrast(&source, &tone, &blurred(grid, &source, &tone, 30.0 * z));
    let skin = blurred(grid, &source, &skin_likeness(&source), 3.0 * z);
    let light = skin_lift(&source, &contrast, &skin);
    let colors = saturate(&source, &light, &skin);
    let glowing = glow(grid, &source, &light, &colors, z);

    pull(&source, &glowing, strength)
}

fn read_source(image: &Image) -> Source {
    let table: [f64; 256] = from_fn(|value| srgb_to_linear_f64(value as u8));
    let pixels = image.pixels().as_chunks::<4>().0.iter();
    let alpha = pixels.clone().map(|p| f32::from(p[3]) / 255.0).collect();
    let lab = pixels
        .map(|p| {
            if p[3] == 0 {
                [0.0; 3]
            } else {
                linear_to_oklab([0, 1, 2].map(|k| table[usize::from(p[k])])).map(|v| v as f32)
            }
        })
        .collect();

    Source { alpha, lab }
}

fn blurred(grid: Grid, source: &Source, plane: &[f32], sigma: f64) -> Plane {
    weighted_blur(grid, &source.alpha, &[plane], sigma)
        .pop()
        .unwrap_or_default()
}

fn unit(value: f32) -> f32 {
    value.clamp(0.0, 1.0)
}

fn chroma(lab: &[f32; 3]) -> f32 {
    let (a, b) = (f64::from(lab[1]), f64::from(lab[2]));

    libm::sqrt(a * a + b * b) as f32
}

fn hue(lab: &[f32; 3]) -> f32 {
    let degrees = libm::atan2(f64::from(lab[2]), f64::from(lab[1])).to_degrees();

    (if degrees < 0.0 {
        degrees + 360.0
    } else {
        degrees
    }) as f32
}

fn to_linear(lab: [f32; 3]) -> [f32; 3] {
    oklab_to_linear(lab.map(f64::from)).map(|value| unit(value as f32))
}

fn tone_lightness(source: &Source) -> Plane {
    let points = percentile_points(source);

    source
        .lab
        .iter()
        .map(|lab| {
            let light = lab[0];
            let rise = reference(percentile_rank(&points, light)) - light;
            let change = if rise > 0.0 {
                rise * unit((light - 0.5) / 0.2)
            } else {
                rise
            };

            light + change.clamp(-0.2, 0.1)
        })
        .collect()
}

fn percentile_points(source: &Source) -> Vec<(f32, f32)> {
    let mut counts = vec![0_u64; LEVELS];
    for (lab, alpha) in source.lab.iter().zip(&source.alpha) {
        if *alpha > 0.0 {
            counts[(unit(lab[0]) * (LEVELS - 1) as f32).round() as usize] += 1;
        }
    }
    let total: u64 = counts.iter().sum();
    let cumulative: Vec<u64> = counts
        .iter()
        .scan(0, |sum, count| {
            *sum += count;
            Some(*sum)
        })
        .collect();
    let values: Vec<f32> = (0..=100_u64)
        .map(|rank| {
            let need = (total * rank).div_ceil(100).max(1);
            let level = cumulative.partition_point(|count| *count < need);

            level.min(LEVELS - 1) as f32 / (LEVELS - 1) as f32
        })
        .collect();

    (0..=100)
        .filter(|rank| *rank == 100 || values[*rank] != values[*rank + 1])
        .map(|rank| (values[rank], rank as f32 / 100.0))
        .collect()
}

fn percentile_rank(points: &[(f32, f32)], light: f32) -> f32 {
    let below = points.partition_point(|(value, _)| *value <= light);
    let low = below.checked_sub(1).map(|index| points[index]);

    match (low, points.get(below)) {
        (None, _) => 0.0,
        (Some((_, rank)), None) => rank,
        (Some((from, from_rank)), Some((to, to_rank))) => {
            from_rank + (to_rank - from_rank) * (light - from) / (to - from)
        }
    }
}

fn reference(rank: f32) -> f32 {
    let position = rank * 20.0;
    let index = (position as usize).min(19);

    REFERENCE[index] + (REFERENCE[index + 1] - REFERENCE[index]) * (position - index as f32)
}

fn local_contrast(source: &Source, tone: &[f32], blurred: &[f32]) -> Plane {
    source
        .lab
        .iter()
        .zip(tone)
        .zip(blurred)
        .map(|((lab, tone), blurred)| {
            let delta = 0.3 * (tone - blurred);
            let delta = if delta < 0.0 {
                delta * (1.0 - unit((lab[0] - 0.72) / 0.12))
            } else {
                delta
            };

            tone + delta
        })
        .collect()
}

fn skin_likeness(source: &Source) -> Plane {
    source
        .lab
        .iter()
        .zip(&source.alpha)
        .map(|(lab, alpha)| {
            let chroma = chroma(lab);
            let likeness = unit((lab[0] - 0.78) / 0.06)
                * unit((chroma - 0.012) / 0.01)
                * unit((0.085 - chroma) / 0.02)
                * unit(1.0 - (hue(lab) - 50.0).abs() / 40.0);

            if *alpha > 0.0 { likeness } else { 0.0 }
        })
        .collect()
}

fn skin_lift(source: &Source, contrast: &[f32], skin: &[f32]) -> Plane {
    source
        .lab
        .iter()
        .zip(contrast)
        .zip(skin)
        .map(|((lab, contrast), skin)| contrast + skin * (contrast.max(lab[0] + 0.012) - contrast))
        .collect()
}

fn saturate(source: &Source, light: &[f32], skin: &[f32]) -> Vec<[f32; 3]> {
    source
        .lab
        .iter()
        .zip(light)
        .zip(skin)
        .map(|((lab, light), skin)| {
            let chroma = chroma(lab);
            let boost =
                1.0 + 0.75 * (1.0 - unit(chroma / 0.25)) * unit(chroma / 0.02) * (1.0 - 0.8 * skin);

            to_linear([*light, lab[1] * boost, lab[2] * boost])
        })
        .collect()
}

fn glow(grid: Grid, source: &Source, light: &[f32], colors: &[[f32; 3]], z: f64) -> Vec<[f32; 3]> {
    let lit: Vec<[f32; 3]> = colors
        .iter()
        .zip(light)
        .map(|(color, light)| color.map(|value| value * unit((light - 0.82) / 0.15)))
        .collect();
    let channels: [Plane; 3] = from_fn(|k| lit.iter().map(|color| color[k]).collect());
    let planes = [&channels[0][..], &channels[1][..], &channels[2][..]];
    let near = weighted_blur(grid, &source.alpha, &planes, 14.0 * z);
    let far = weighted_blur(grid, &source.alpha, &planes, 45.0 * z);

    colors
        .iter()
        .enumerate()
        .map(|(i, color)| {
            from_fn(|k| {
                let glow = unit(0.3 * GLOW_TINT[k] * 0.6 * (near[k][i] + far[k][i]));

                1.0 - (1.0 - color[k]) * (1.0 - glow)
            })
        })
        .collect()
}

fn pull(source: &Source, colors: &[[f32; 3]], strength: u32) -> Vec<[f32; 3]> {
    let share = strength as f32 / 100.0;

    source
        .lab
        .iter()
        .zip(colors)
        .map(|(lab, color)| {
            let target = linear_to_oklab(color.map(f64::from));

            to_linear(from_fn(|k| lab[k] + (target[k] as f32 - lab[k]) * share))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        HdrError, check_request, hdr_colors, percentile_points, percentile_rank, read_source,
        reference, tone_lightness,
    };
    use crate::color::{linear_to_srgb, srgb_to_linear_f64};
    use crate::gradient::oklab_to_linear;
    use crate::image::Image;
    use crate::pick::linear_to_oklab;

    fn rgb_of(light: f64, chroma: f64, degrees: f64) -> [u8; 3] {
        let radians = degrees.to_radians();
        let linear = oklab_to_linear([
            light,
            chroma * libm::cos(radians),
            chroma * libm::sin(radians),
        ]);

        linear.map(|v| linear_to_srgb(v as f32))
    }

    fn lab_of(rgb: &[u8]) -> [f64; 3] {
        linear_to_oklab([0, 1, 2].map(|k| srgb_to_linear_f64(rgb[k])))
    }

    fn scene(width: u32, height: u32) -> Image {
        let pixels = (0..width * height)
            .flat_map(|i| {
                let (x, y) = (i % width, i / width);
                let alpha = if (x / 7 + y / 5) % 6 == 0 { 0 } else { 255 };
                [
                    ((x * 5 + y * 2) % 256) as u8,
                    ((x * 3 + y * 7 + 40) % 256) as u8,
                    ((x * x / 9 + y) % 256) as u8,
                    alpha,
                ]
            })
            .collect();

        Image::new(width, height, pixels).expect("作れる")
    }

    fn transposed(image: &Image) -> Image {
        let (width, height) = (image.width() as usize, image.height() as usize);
        let pixels = (0..width * height)
            .flat_map(|i| {
                let at = ((i % height) * width + i / height) * 4;
                image.pixels()[at..at + 4].to_vec()
            })
            .collect();

        Image::new(image.height(), image.width(), pixels).expect("作れる")
    }

    // 上 40% が patch の色、下 60% が白い絵。patch は明るさの順位が低いので、手本に移すと暗くなる側になる。
    fn patch_over_white(patch: [u8; 3]) -> Image {
        let (width, height) = (96_u32, 64_u32);
        let pixels = (0..width * height)
            .flat_map(|i| {
                let color = if i / width < 26 {
                    patch
                } else {
                    [250, 250, 250]
                };
                [color[0], color[1], color[2], 255]
            })
            .collect();

        Image::new(width, height, pixels).expect("作れる")
    }

    fn patch_lightness(image: &Image, colors: &[[f32; 3]]) -> (f64, f64) {
        let at = (10 * 96 + 40) as usize;
        let before = lab_of(&image.pixels()[at * 4..at * 4 + 3])[0];
        let after = linear_to_oklab(colors[at].map(f64::from))[0];

        (before, after)
    }

    #[test]
    fn 強さを上げるほど元から離れる() {
        let image = scene(120, 80);
        let distance = |strength| {
            let colors = hdr_colors(&image, strength).expect("計算できる");
            let sum: f64 = image
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .zip(&colors)
                .filter(|(pixel, _)| pixel[3] > 0)
                .map(|(pixel, color)| {
                    let before = lab_of(pixel);
                    let after = linear_to_oklab(color.map(f64::from));
                    (0..3).map(|k| (after[k] - before[k]).abs()).sum::<f64>()
                })
                .sum();
            sum
        };

        let [low, middle, high] = [10, 50, 100].map(distance);

        assert!(
            0.0 < low && low < middle && middle < high,
            "{low} {middle} {high}"
        );
    }

    #[test]
    fn 肌の守りの真ん中の色の見本は暗くならない() {
        // sRGB に入る組だけ（L 0.95・彩度 0.06 は入らず、切ると色相が 65 度にずれる）。
        for (light, chroma) in [(0.85, 0.03), (0.9, 0.045), (0.9, 0.06), (0.95, 0.03)] {
            let image = patch_over_white(rgb_of(light, chroma, 50.0));
            let colors = hdr_colors(&image, 100).expect("計算できる");

            let (before, after) = patch_lightness(&image, &colors);

            assert!(after >= before - 1e-3, "L {before} → {after}");
        }
    }

    #[test]
    fn 肌の色でなければ同じ見本が暗くなる() {
        let image = patch_over_white(rgb_of(0.9, 0.045, 230.0));
        let colors = hdr_colors(&image, 100).expect("計算できる");

        let (before, after) = patch_lightness(&image, &colors);

        assert!(after < before - 0.05, "L {before} → {after}");
    }

    #[test]
    fn 縦横を入れ替えた絵の色は入れ替えた結果とビットまで同じになる() {
        let image = scene(210, 130);
        let swapped = transposed(&image);

        let normal = hdr_colors(&image, 70).expect("計算できる");
        let other = hdr_colors(&swapped, 70).expect("計算できる");
        let expected = hdr_colors(&transposed(&swapped), 70).expect("計算できる");

        let back: Vec<[f32; 3]> = (0..210 * 130)
            .map(|i| other[(i % 210) * 130 + i / 210])
            .collect();
        assert_eq!(back, normal);
        assert_eq!(expected, normal);
    }

    #[test]
    fn 透明な画素の色はほかの画素の結果に影響しない() {
        let image = scene(90, 60);
        let mut hidden = image.pixels().to_vec();
        for pixel in hidden
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .filter(|pixel| pixel[3] == 0)
        {
            pixel[..3].copy_from_slice(&[255, 0, 255]);
        }
        let other = Image::new(90, 60, hidden).expect("作れる");

        let a = hdr_colors(&image, 80).expect("計算できる");
        let b = hdr_colors(&other, 80).expect("計算できる");

        let visible = |colors: &[[f32; 3]]| -> Vec<[f32; 3]> {
            image
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .zip(colors)
                .filter(|(pixel, _)| pixel[3] > 0)
                .map(|(_, color)| *color)
                .collect()
        };
        assert_eq!(visible(&a), visible(&b));
    }

    #[test]
    fn 計算した色はどれも0から1に収まる() {
        let colors = hdr_colors(&scene(100, 70), 100).expect("計算できる");

        assert!(colors.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
    }

    #[test]
    fn 全部透明な絵でも計算できる() {
        let image = Image::new(4, 3, vec![0; 48]).expect("作れる");

        let colors = hdr_colors(&image, 50).expect("計算できる");

        assert_eq!(colors.len(), 12);
        assert!(colors.iter().flatten().all(|v| v.is_finite()));
    }

    #[test]
    fn 強さは1から100の整数で四角は33554432画素まで() {
        assert_eq!(check_request(10, 10, 1), Ok(()));
        assert_eq!(check_request(10, 10, 100), Ok(()));
        assert_eq!(check_request(10, 10, 0), Err(HdrError::StrengthOutOfRange));
        assert_eq!(
            check_request(10, 10, 101),
            Err(HdrError::StrengthOutOfRange)
        );
        assert_eq!(check_request(8192, 4096, 50), Ok(()));
        assert_eq!(check_request(8192, 4097, 50), Err(HdrError::TooLarge));
    }

    #[test]
    fn 手本の分布は5パーセントおきの点の間を直線でつなぐ() {
        assert_eq!(reference(0.0), 0.058);
        assert_eq!(reference(1.0), 1.0);
        assert!((reference(0.05) - 0.270).abs() < 1e-6);
        assert!((reference(0.025) - (0.058 + 0.270) / 2.0).abs() < 1e-6);
        assert!((reference(0.975) - (0.951 + 1.0) / 2.0).abs() < 1e-6);
    }

    #[test]
    fn 同じ明るさの点が続くときは最後の点の順位を使う() {
        // 半分が黒、半分が白。0〜50% の点は全部 0、51〜100% の点は全部 1。続く点は最後の点（50% と 100%）だけが残る。
        let pixels = (0..8)
            .flat_map(|i| {
                if i < 4 {
                    [0, 0, 0, 255]
                } else {
                    [255, 255, 255, 255]
                }
            })
            .collect();
        let source = read_source(&Image::new(8, 1, pixels).expect("作れる"));

        let points = percentile_points(&source);

        assert_eq!(points.len(), 2);
        assert_eq!(points[0], (0.0, 0.5));
        assert_eq!(points[1], (1.0, 1.0));
        assert_eq!(percentile_rank(&points, 0.0), 0.5);
        assert!((percentile_rank(&points, 0.5) - 0.75).abs() < 1e-6);
        assert_eq!(percentile_rank(&points, 1.0), 1.0);
    }

    #[test]
    fn 明暗は暗い所を明るくせず変わる量は下がる側0_2上がる側0_1までに収まる() {
        let source = read_source(&scene(100, 70));

        let tone = tone_lightness(&source);

        for (lab, new) in source.lab.iter().zip(&tone) {
            let change = new - lab[0];
            assert!((-0.2 - 1e-6..=0.1 + 1e-6).contains(&change), "{change}");
            if lab[0] <= 0.5 {
                assert!(change <= 1e-6, "L {} → {new}", lab[0]);
            }
        }
    }
}
