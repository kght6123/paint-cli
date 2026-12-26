use crate::color::{linear_table, linear_to_srgb};
use crate::image::{Image, ImageError};

pub const DEFAULT_MAX_SIDE: u32 = 1092;
pub const MAX_SIDE_LIMIT: u32 = 8192;

const LANCZOS_REACH: f64 = 3.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bbox {
    pub h: u32,
    pub w: u32,
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewPlan {
    pub out_h: u32,
    pub out_w: u32,
    pub scale_x: f64,
    pub scale_y: f64,
    pub src: Bbox,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sampling {
    Lanczos,
    Nearest,
}

#[derive(Debug, Eq, PartialEq)]
pub enum ViewError {
    EmptyBbox,
    Image(ImageError),
    InvalidMaxSide,
    InvalidScale,
    OutsideImage,
}

type Taps = Vec<Vec<(usize, f32)>>;

impl ViewPlan {
    #[must_use]
    pub fn viewport_to_canvas(&self, viewport_x: f64, viewport_y: f64) -> (f64, f64) {
        (
            f64::from(self.src.x) + viewport_x / self.scale_x,
            f64::from(self.src.y) + viewport_y / self.scale_y,
        )
    }

    #[must_use]
    pub fn canvas_to_viewport(&self, canvas_x: f64, canvas_y: f64) -> (f64, f64) {
        (
            (canvas_x - f64::from(self.src.x)) * self.scale_x,
            (canvas_y - f64::from(self.src.y)) * self.scale_y,
        )
    }
}

pub fn padded_bbox(bbox: Bbox, pad: u32, width: u32, height: u32) -> Result<Bbox, ViewError> {
    if bbox.w == 0 || bbox.h == 0 {
        return Err(ViewError::EmptyBbox);
    }
    let (x, w) = pad_axis(bbox.x, bbox.w, pad, width)?;
    let (y, h) = pad_axis(bbox.y, bbox.h, pad, height)?;
    Ok(Bbox { h, w, x, y })
}

pub fn plan_view(src: Bbox, scale: f64, max_side: u32) -> Result<ViewPlan, ViewError> {
    if !(scale.is_finite() && scale > 0.0) {
        return Err(ViewError::InvalidScale);
    }
    if max_side == 0 || max_side > MAX_SIDE_LIMIT {
        return Err(ViewError::InvalidMaxSide);
    }
    let longest = f64::from(src.w.max(src.h));
    let effective = scale.min(f64::from(max_side) / longest);
    let out_w = scaled_len(src.w, effective);
    let out_h = scaled_len(src.h, effective);
    Ok(ViewPlan {
        out_h,
        out_w,
        scale_x: f64::from(out_w) / f64::from(src.w),
        scale_y: f64::from(out_h) / f64::from(src.h),
        src,
    })
}

pub fn resample(src: &Image, plan: &ViewPlan, sampling: Sampling) -> Result<Image, ViewError> {
    let pixels = sample_pixels(src, plan, sampling)?;
    Image::new(plan.out_w, plan.out_h, pixels).map_err(ViewError::Image)
}

fn lanczos_taps(src_len: u32, out_len: u32) -> Taps {
    let ratio = f64::from(src_len) / f64::from(out_len);
    let stretch = ratio.max(1.0);
    let reach = LANCZOS_REACH * stretch;
    let last = i64::from(src_len) - 1;
    (0..out_len)
        .map(|index| {
            let center = (f64::from(index) + 0.5) * ratio;
            let first = (center - reach - 0.5).ceil() as i64;
            let end = (center + reach - 0.5).floor() as i64;
            let raw: Vec<(usize, f64)> = (first..=end)
                .map(|at| {
                    let distance = (at as f64 + 0.5 - center) / stretch;
                    (at.clamp(0, last) as usize, lanczos(distance))
                })
                .collect();
            let total: f64 = raw.iter().map(|tap| tap.1).sum();
            raw.into_iter()
                .map(|(at, weight)| (at, (weight / total) as f32))
                .collect()
        })
        .collect()
}

fn lanczos(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    let pi_x = std::f64::consts::PI * x;
    LANCZOS_REACH * libm::sin(pi_x) * libm::sin(pi_x / LANCZOS_REACH) / (pi_x * pi_x)
}

fn horizontal(src: &Image, plan: &ViewPlan, cols: &Taps) -> Vec<f32> {
    let table = linear_table();
    let width = src.width() as usize;
    let mut mixed = Vec::with_capacity(cols.len() * plan.src.h as usize * 4);
    for row in 0..plan.src.h as usize {
        let start = ((plan.src.y as usize + row) * width + plan.src.x as usize) * 4;
        let line = &src.pixels()[start..];
        for taps in cols {
            let mut sum = [0.0_f32; 4];
            for &(at, weight) in taps {
                let pixel = &line[at * 4..at * 4 + 4];
                let alpha = f32::from(pixel[3]) / 255.0;
                sum[0] += weight * alpha * table[usize::from(pixel[0])];
                sum[1] += weight * alpha * table[usize::from(pixel[1])];
                sum[2] += weight * alpha * table[usize::from(pixel[2])];
                sum[3] += weight * alpha;
            }
            mixed.extend(sum);
        }
    }
    mixed
}

fn encode(pixel: &[f32]) -> [u8; 4] {
    let alpha = pixel[3].clamp(0.0, 1.0);
    let alpha8 = (alpha * 255.0).round() as u8;
    if alpha8 == 0 {
        return [0, 0, 0, 0];
    }
    let color = |value: f32| linear_to_srgb((value / alpha).clamp(0.0, 1.0));
    [color(pixel[0]), color(pixel[1]), color(pixel[2]), alpha8]
}

fn ensure_inside(src: &Image, area: Bbox) -> Result<(), ViewError> {
    let right = u64::from(area.x) + u64::from(area.w);
    let bottom = u64::from(area.y) + u64::from(area.h);
    if right > u64::from(src.width()) || bottom > u64::from(src.height()) {
        return Err(ViewError::OutsideImage);
    }
    Ok(())
}

fn lanczos_pixels(src: &Image, plan: &ViewPlan) -> Vec<u8> {
    let cols = lanczos_taps(plan.src.w, plan.out_w);
    let rows = lanczos_taps(plan.src.h, plan.out_h);
    let across = horizontal(src, plan, &cols);
    let mixed = vertical(&across, plan.out_w as usize, &rows);
    let (chunks, _) = mixed.as_chunks::<4>();
    chunks.iter().flat_map(|pixel| encode(pixel)).collect()
}

fn nearest_pixels(src: &Image, plan: &ViewPlan) -> Vec<u8> {
    let cols = nearest_indices(plan.src.w, plan.out_w);
    let rows = nearest_indices(plan.src.h, plan.out_h);
    let width = src.width() as usize;
    let mut pixels = Vec::with_capacity(cols.len() * rows.len() * 4);
    for row in &rows {
        for col in &cols {
            let at = ((plan.src.y as usize + row) * width + plan.src.x as usize + col) * 4;
            pixels.extend_from_slice(&src.pixels()[at..at + 4]);
        }
    }
    pixels
}

fn nearest_indices(src_len: u32, out_len: u32) -> Vec<usize> {
    let ratio = f64::from(src_len) / f64::from(out_len);
    (0..out_len)
        .map(|index| {
            (((f64::from(index) + 0.5) * ratio).floor() as usize).min(src_len as usize - 1)
        })
        .collect()
}

fn pad_axis(start: u32, len: u32, pad: u32, limit: u32) -> Result<(u32, u32), ViewError> {
    if start >= limit {
        return Err(ViewError::OutsideImage);
    }
    let begin = start.saturating_sub(pad);
    let end = (u64::from(start) + u64::from(len) + u64::from(pad)).min(u64::from(limit));
    let end = u32::try_from(end).unwrap_or(limit);
    Ok((begin, end - begin))
}

fn scaled_len(len: u32, scale: f64) -> u32 {
    ((f64::from(len) * scale).round() as u32).max(1)
}

fn sample_pixels(src: &Image, plan: &ViewPlan, sampling: Sampling) -> Result<Vec<u8>, ViewError> {
    ensure_inside(src, plan.src)?;
    Ok(match sampling {
        Sampling::Lanczos => lanczos_pixels(src, plan),
        Sampling::Nearest => nearest_pixels(src, plan),
    })
}

fn vertical(across: &[f32], out_w: usize, rows: &Taps) -> Vec<f32> {
    let mut mixed = Vec::with_capacity(rows.len() * out_w * 4);
    for taps in rows {
        for col in 0..out_w {
            let mut sum = [0.0_f32; 4];
            for &(row, weight) in taps {
                let at = (row * out_w + col) * 4;
                for (total, value) in sum.iter_mut().zip(&across[at..at + 4]) {
                    *total += weight * value;
                }
            }
            mixed.extend(sum);
        }
    }
    mixed
}

#[cfg(test)]
mod tests {
    use super::{Bbox, MAX_SIDE_LIMIT, Sampling, ViewError, padded_bbox, plan_view, resample};
    use crate::color::{linear_to_srgb, srgb_to_linear};
    use crate::image::Image;

    fn make(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Image {
        let mut pixels = Vec::new();
        for y in 0..h {
            for x in 0..w {
                pixels.extend(f(x, y));
            }
        }
        Image::new(w, h, pixels).unwrap_or_else(|e| panic!("画像を作れない: {e:?}"))
    }

    fn whole(image: &Image) -> Bbox {
        Bbox {
            h: image.height(),
            w: image.width(),
            x: 0,
            y: 0,
        }
    }

    fn run(image: &Image, bbox: Bbox, scale: f64, sampling: Sampling) -> Image {
        let plan = plan_view(bbox, scale, 1092).unwrap_or_else(|e| panic!("計画: {e:?}"));
        resample(image, &plan, sampling).unwrap_or_else(|e| panic!("変換: {e:?}"))
    }

    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let at = (y * image.width() + x) as usize * 4;
        [
            image.pixels()[at],
            image.pixels()[at + 1],
            image.pixels()[at + 2],
            image.pixels()[at + 3],
        ]
    }

    #[test]
    fn 余白は4辺に足される() {
        let bbox = Bbox {
            h: 10,
            w: 20,
            x: 30,
            y: 40,
        };

        let padded = padded_bbox(bbox, 5, 200, 200);

        assert_eq!(
            padded,
            Ok(Bbox {
                h: 20,
                w: 30,
                x: 25,
                y: 35
            })
        );
    }

    #[test]
    fn 余白が画像の外に出る分は切り詰められる() {
        let bbox = Bbox {
            h: 10,
            w: 10,
            x: 2,
            y: 95,
        };

        let padded = padded_bbox(bbox, 5, 100, 100);

        assert_eq!(
            padded,
            Ok(Bbox {
                h: 10,
                w: 17,
                x: 0,
                y: 90
            })
        );
    }

    #[test]
    fn 余白が0ならそのまま() {
        let bbox = Bbox {
            h: 3,
            w: 4,
            x: 1,
            y: 2,
        };

        assert_eq!(padded_bbox(bbox, 0, 10, 10), Ok(bbox));
    }

    #[test]
    fn bbox自体が画像からはみ出す分も切り詰められる() {
        let bbox = Bbox {
            h: 10,
            w: 100,
            x: 50,
            y: 0,
        };

        assert_eq!(
            padded_bbox(bbox, 0, 80, 80),
            Ok(Bbox {
                h: 10,
                w: 30,
                x: 50,
                y: 0
            })
        );
    }

    #[test]
    fn 巨大な余白でもあふれずに画像全体になる() {
        let bbox = Bbox {
            h: 1,
            w: 1,
            x: 5,
            y: 5,
        };

        assert_eq!(
            padded_bbox(bbox, u32::MAX, 10, 20),
            Ok(Bbox {
                h: 20,
                w: 10,
                x: 0,
                y: 0
            })
        );
    }

    #[test]
    fn 幅か高さが0のbboxは断る() {
        let wide = Bbox {
            h: 0,
            w: 5,
            x: 0,
            y: 0,
        };
        let tall = Bbox {
            h: 5,
            w: 0,
            x: 0,
            y: 0,
        };

        assert_eq!(padded_bbox(wide, 3, 10, 10), Err(ViewError::EmptyBbox));
        assert_eq!(padded_bbox(tall, 3, 10, 10), Err(ViewError::EmptyBbox));
    }

    #[test]
    fn 左上が画像の外のbboxは余白で届いても断る() {
        let right = Bbox {
            h: 5,
            w: 5,
            x: 10,
            y: 0,
        };
        let below = Bbox {
            h: 5,
            w: 5,
            x: 0,
            y: 10,
        };

        assert_eq!(
            padded_bbox(right, 100, 10, 10),
            Err(ViewError::OutsideImage)
        );
        assert_eq!(
            padded_bbox(below, 100, 10, 10),
            Err(ViewError::OutsideImage)
        );
    }

    #[test]
    fn 長い辺が上限を超える倍率は上限で頭打ちになる() {
        let bbox = Bbox {
            h: 1000,
            w: 2000,
            x: 0,
            y: 0,
        };

        let plan = plan_view(bbox, 1.0, 1092).unwrap_or_else(|e| panic!("{e:?}"));

        assert_eq!((plan.out_w, plan.out_h), (1092, 546));
        assert!((plan.scale_x - 1092.0 / 2000.0).abs() < 1e-12);
        assert!((plan.scale_y - 546.0 / 1000.0).abs() < 1e-12);
    }

    #[test]
    fn 実際の倍率は整数pxに丸めた出力から計算し直される() {
        let bbox = Bbox {
            h: 3,
            w: 7,
            x: 0,
            y: 0,
        };

        let plan = plan_view(bbox, 0.5, 1092).unwrap_or_else(|e| panic!("{e:?}"));

        assert_eq!((plan.out_w, plan.out_h), (4, 2));
        assert!((plan.scale_x - 4.0 / 7.0).abs() < 1e-12);
        assert!((plan.scale_y - 2.0 / 3.0).abs() < 1e-12);
    }

    #[test]
    fn 小さくしすぎても出力は1px以上になる() {
        let bbox = Bbox {
            h: 10,
            w: 1000,
            x: 0,
            y: 0,
        };

        let plan = plan_view(bbox, 0.0001, 1092).unwrap_or_else(|e| panic!("{e:?}"));

        assert_eq!((plan.out_w, plan.out_h), (1, 1));
    }

    #[test]
    fn 拡大もできて上限の範囲に収まる() {
        let bbox = Bbox {
            h: 10,
            w: 20,
            x: 0,
            y: 0,
        };

        let plan = plan_view(bbox, 4.0, 1092).unwrap_or_else(|e| panic!("{e:?}"));

        assert_eq!((plan.out_w, plan.out_h), (80, 40));
        assert!((plan.scale_x - 4.0).abs() < 1e-12);
    }

    #[test]
    fn 倍率が0以下や数でないときは断る() {
        let bbox = Bbox {
            h: 10,
            w: 10,
            x: 0,
            y: 0,
        };

        for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(plan_view(bbox, scale, 1092), Err(ViewError::InvalidScale));
        }
    }

    #[test]
    fn 上限が0か大きすぎるときは断る() {
        let bbox = Bbox {
            h: 10,
            w: 10,
            x: 0,
            y: 0,
        };

        assert_eq!(plan_view(bbox, 1.0, 0), Err(ViewError::InvalidMaxSide));
        assert_eq!(
            plan_view(bbox, 1.0, MAX_SIDE_LIMIT + 1),
            Err(ViewError::InvalidMaxSide)
        );
        assert!(plan_view(bbox, 1.0, MAX_SIDE_LIMIT).is_ok());
    }

    #[test]
    fn 座標の変換はキャンバス座標を原点プラス出力座標割る倍率で求める() {
        let bbox = Bbox {
            h: 10,
            w: 20,
            x: 10,
            y: 20,
        };
        let plan = plan_view(bbox, 2.0, 1092).unwrap_or_else(|e| panic!("{e:?}"));

        assert_eq!(plan.viewport_to_canvas(6.0, 8.0), (13.0, 24.0));
        assert_eq!(plan.canvas_to_viewport(13.0, 24.0), (6.0, 8.0));
    }

    #[test]
    fn 座標の往復の誤差は1e_9以下() {
        let bbox = Bbox {
            h: 333,
            w: 777,
            x: 41,
            y: 59,
        };
        let plan = plan_view(bbox, 0.37, 1092).unwrap_or_else(|e| panic!("{e:?}"));

        for (x, y) in [(0.0, 0.0), (12.345, 67.89), (276.5, 122.25), (1e4, 1e4)] {
            let (cx, cy) = plan.viewport_to_canvas(x, y);
            let (vx, vy) = plan.canvas_to_viewport(cx, cy);

            assert!((vx - x).abs() <= 1e-9 && (vy - y).abs() <= 1e-9);
        }
    }

    #[test]
    fn 範囲が画像からはみ出す計画は変換できない() {
        let image = make(4, 4, |_, _| [1, 2, 3, 255]);
        let bbox = Bbox {
            h: 2,
            w: 3,
            x: 2,
            y: 0,
        };
        let plan = plan_view(bbox, 1.0, 1092).unwrap_or_else(|e| panic!("{e:?}"));

        assert_eq!(
            resample(&image, &plan, Sampling::Nearest),
            Err(ViewError::OutsideImage)
        );
        assert_eq!(
            resample(&image, &plan, Sampling::Lanczos),
            Err(ViewError::OutsideImage)
        );
    }

    #[test]
    fn 最近傍の拡大は元の画素がブロックになる() {
        let image = make(2, 1, |x, _| {
            if x == 0 {
                [10, 20, 30, 255]
            } else {
                [40, 50, 60, 128]
            }
        });

        let out = run(&image, whole(&image), 3.0, Sampling::Nearest);

        assert_eq!((out.width(), out.height()), (6, 3));
        for x in 0..6 {
            let expected = if x < 3 {
                [10, 20, 30, 255]
            } else {
                [40, 50, 60, 128]
            };
            assert_eq!(pixel(&out, x, 1), expected);
        }
    }

    #[test]
    fn 最近傍の縮小は出力の画素の中心が落ちる元の画素を選ぶ() {
        let image = make(4, 1, |x, _| [u8::try_from(x).unwrap_or(0) * 10, 0, 0, 255]);

        let out = run(&image, whole(&image), 0.5, Sampling::Nearest);

        assert_eq!((pixel(&out, 0, 0)[0], pixel(&out, 1, 0)[0]), (10, 30));
    }

    #[test]
    fn 最近傍は透明な画素の色もそのまま写す() {
        let image = make(1, 1, |_, _| [9, 8, 7, 0]);

        let out = run(&image, whole(&image), 2.0, Sampling::Nearest);

        assert_eq!(pixel(&out, 1, 1), [9, 8, 7, 0]);
    }

    #[test]
    fn 切り出しは範囲の中の画素だけを使う() {
        let image = make(4, 4, |x, y| {
            [u8::try_from(x * 10 + y).unwrap_or(0), 0, 0, 255]
        });
        let bbox = Bbox {
            h: 2,
            w: 2,
            x: 1,
            y: 2,
        };

        let out = run(&image, bbox, 1.0, Sampling::Nearest);

        assert_eq!((out.width(), out.height()), (2, 2));
        assert_eq!(pixel(&out, 0, 0)[0], 12);
        assert_eq!(pixel(&out, 1, 1)[0], 23);
    }

    #[test]
    fn ランツォシュの等倍は画素が変わらない() {
        let image = make(5, 4, |x, y| {
            let v = u8::try_from(x * 40 + y * 7).unwrap_or(0);
            [v, 255 - v, v / 2, u8::try_from(100 + x * 30).unwrap_or(0)]
        });

        let out = run(&image, whole(&image), 1.0, Sampling::Lanczos);

        assert_eq!(out, image);
    }

    #[test]
    fn ランツォシュは単色なら拡大でも縮小でも同じ色のまま() {
        let image = make(9, 7, |_, _| [200, 100, 50, 255]);

        for scale in [0.3, 2.5] {
            let out = run(&image, whole(&image), scale, Sampling::Lanczos);

            for y in 0..out.height() {
                for x in 0..out.width() {
                    assert_eq!(pixel(&out, x, y), [200, 100, 50, 255]);
                }
            }
        }
    }

    #[test]
    fn ランツォシュは半透明の単色でも色と透明度が変わらない() {
        let image = make(6, 6, |_, _| [30, 160, 220, 100]);

        let out = run(&image, whole(&image), 0.5, Sampling::Lanczos);

        assert_eq!(pixel(&out, 1, 1), [30, 160, 220, 100]);
    }

    #[test]
    fn ランツォシュの縮小は黒と白を光の量で平均する() {
        let image = make(2, 1, |x, _| {
            if x == 0 {
                [255, 255, 255, 255]
            } else {
                [0, 0, 0, 255]
            }
        });

        let out = run(&image, whole(&image), 0.5, Sampling::Lanczos);

        let gray = linear_to_srgb(0.5);
        assert_eq!(pixel(&out, 0, 0), [gray, gray, gray, 255]);
        assert!((187..=188).contains(&gray));
        assert!(srgb_to_linear(gray) > 0.45);
    }

    #[test]
    fn ランツォシュの縮小は窓を広げて細かい縞を平均する() {
        let image = make(60, 1, |x, _| {
            if x % 2 == 0 {
                [255, 255, 255, 255]
            } else {
                [0, 0, 0, 255]
            }
        });

        let out = run(&image, whole(&image), 0.2, Sampling::Lanczos);

        for x in 5..7 {
            assert!((srgb_to_linear(pixel(&out, x, 0)[0]) - 0.5).abs() < 0.05);
        }
    }

    #[test]
    fn ランツォシュはほぼ透明な混ざり方なら色も含めて0にそろえる() {
        let image = make(9, 1, |x, _| {
            if x == 4 {
                [255, 255, 255, 1]
            } else {
                [0, 0, 0, 0]
            }
        });

        let out = run(&image, whole(&image), 1.0 / 9.0, Sampling::Lanczos);

        assert_eq!(pixel(&out, 0, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn ランツォシュは透明な画素の色を隣に混ぜない() {
        let image = make(2, 1, |x, _| {
            if x == 0 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 0]
            }
        });

        let out = run(&image, whole(&image), 0.5, Sampling::Lanczos);

        let mixed = pixel(&out, 0, 0);
        assert_eq!((mixed[0], mixed[1], mixed[2]), (255, 0, 0));
        assert!(mixed[3] > 100 && mixed[3] < 160);
    }

    #[test]
    fn ランツォシュの出力は計画の大きさになる() {
        let image = make(10, 6, |x, _| [u8::try_from(x).unwrap_or(0), 0, 0, 255]);
        let bbox = Bbox {
            h: 4,
            w: 8,
            x: 1,
            y: 1,
        };

        let out = run(&image, bbox, 1.5, Sampling::Lanczos);

        assert_eq!((out.width(), out.height()), (12, 6));
    }

    #[test]
    fn 切り出しの外の色はランツォシュに混ざらない() {
        let image = make(4, 1, |x, _| {
            if x < 2 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            }
        });
        let bbox = Bbox {
            h: 1,
            w: 2,
            x: 2,
            y: 0,
        };

        let out = run(&image, bbox, 0.5, Sampling::Lanczos);

        assert_eq!(pixel(&out, 0, 0), [0, 0, 255, 255]);
    }
}
