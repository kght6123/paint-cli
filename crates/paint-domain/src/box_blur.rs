// 絵の外を「いちばん近い縁の画素」とみなす、箱のぼかし 3 回（縦横）。透明度で重みを付ける。
// 縦と横のどちらを先にかけるかで答えが 1 ビットでもずれないよう、両方の順の平均を取る（縦横を入れ替えた絵では、答えも完全に入れ替わる）。

const MIN_WEIGHT: f32 = 1e-9;
const TILE: usize = 32;

pub(crate) type Plane = Vec<f32>;

#[derive(Clone, Copy)]
pub(crate) struct Grid {
    pub height: usize,
    pub width: usize,
}

// 3 回の合計が σ に最も近くなる奇数の幅の組。ちょうどよい幅の前後（奇数 2 つ）から、広いほうを何回使うかを選ぶ。引き分けは少ない側。
#[must_use]
pub(crate) fn box_radii(sigma: f64) -> [usize; 3] {
    let ideal = libm::sqrt(4.0 * sigma * sigma + 1.0) as usize;
    let low = ideal - (1 - ideal % 2);
    let gap = |wide: usize| {
        let variance =
            ((3 - wide) * (low * low - 1) + wide * ((low + 2) * (low + 2) - 1)) as f64 / 12.0;
        (libm::sqrt(variance) - sigma).abs()
    };
    let wide = (1..=3).fold(
        0,
        |best, wide| {
            if gap(wide) < gap(best) { wide } else { best }
        },
    );

    [0, 1, 2].map(|index| (low + if index >= 3 - wide { 2 } else { 0 } - 1) / 2)
}

// 透明度（0〜1）を重みにしたぼかし。planes の各面を、透明な所の値が混ざらないようにぼかして返す。まわりが全部透明なら、その画素の元の値。
pub(crate) fn weighted_blur(
    grid: Grid,
    alpha: &[f32],
    planes: &[&[f32]],
    sigma: f64,
) -> Vec<Plane> {
    let radii = box_radii(sigma);
    let weight = blur(grid, alpha, radii);

    planes
        .iter()
        .map(|plane| {
            let weighted: Plane = plane.iter().zip(alpha).map(|(v, a)| v * a).collect();

            blur(grid, &weighted, radii)
                .iter()
                .zip(&weight)
                .zip(*plane)
                .map(|((sum, weight), own)| {
                    if *weight > MIN_WEIGHT {
                        sum / weight
                    } else {
                        *own
                    }
                })
                .collect()
        })
        .collect()
}

fn blur(grid: Grid, plane: &[f32], radii: [usize; 3]) -> Plane {
    let Grid { height, width } = grid;
    let along = rows(plane, width, radii);
    let rows_first = transposed(
        &rows(&transposed(&along, width, height), height, radii),
        height,
        width,
    );
    let down = rows(&transposed(plane, width, height), height, radii);
    let columns_first = rows(&transposed(&down, height, width), width, radii);

    rows_first
        .iter()
        .zip(&columns_first)
        .map(|(a, b)| (a + b) * 0.5)
        .collect()
}

fn rows(data: &[f32], length: usize, radii: [usize; 3]) -> Plane {
    data.chunks(length)
        .flat_map(|row| {
            radii
                .iter()
                .fold(row.to_vec(), |line, radius| box_pass(&line, *radius))
        })
        .collect()
}

fn box_pass(line: &[f32], radius: usize) -> Plane {
    let last = line.len() - 1;
    let start = f64::from(line[0]) * radius as f64
        + (0..=radius)
            .map(|k| f64::from(line[k.min(last)]))
            .sum::<f64>();
    let scale = 1.0 / (2 * radius + 1) as f64;

    (0..line.len())
        .scan(start, |sum, i| {
            let value = (*sum * scale) as f32;
            *sum += f64::from(line[(i + radius + 1).min(last)])
                - f64::from(line[i.saturating_sub(radius)]);
            Some(value)
        })
        .collect()
}

fn transposed(data: &[f32], width: usize, height: usize) -> Plane {
    let mut out = vec![0.0; data.len()];
    for y0 in (0..height).step_by(TILE) {
        for x0 in (0..width).step_by(TILE) {
            for y in y0..(y0 + TILE).min(height) {
                for x in x0..(x0 + TILE).min(width) {
                    out[x * height + y] = data[y * width + x];
                }
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::{Grid, box_radii, weighted_blur};

    fn noise(width: usize, height: usize) -> Vec<f32> {
        (0..width * height)
            .map(|i| ((i * 7919 + 13) % 251) as f32 / 251.0)
            .collect()
    }

    fn transposed(data: &[f32], width: usize, height: usize) -> Vec<f32> {
        (0..width * height)
            .map(|i| data[(i % height) * width + i / height])
            .collect()
    }

    #[test]
    fn ぼかしの広がりが小さければ幅は1でぼかさない() {
        assert_eq!(box_radii(0.0), [0, 0, 0]);
        assert_eq!(box_radii(0.0024), [0, 0, 0]);
    }

    #[test]
    fn 合計の広がりがぼかしの広がりに最も近い奇数の幅の組を選ぶ() {
        let sigma_of = |radii: [usize; 3]| {
            let variance: f64 = radii
                .iter()
                .map(|r| {
                    let width = (2 * r + 1) as f64;
                    (width * width - 1.0) / 12.0
                })
                .sum();
            variance.sqrt()
        };

        for sigma in [0.4, 1.0, 3.5, 17.0, 42.0, 213.0] {
            let radii = box_radii(sigma);

            assert!(
                (sigma_of(radii) - sigma).abs() < 0.5 + sigma * 0.02,
                "σ={sigma} {radii:?}"
            );
        }
        assert_eq!(box_radii(3.5), [3, 3, 3]);
    }

    #[test]
    fn 一色の面はぼかしても変わらない() {
        let grid = Grid {
            height: 5,
            width: 7,
        };
        let plane = vec![0.25_f32; 35];
        let alpha = vec![1.0_f32; 35];

        let blurred = weighted_blur(grid, &alpha, &[&plane], 2.0);

        assert!(blurred[0].iter().all(|v| (v - 0.25).abs() < 1e-6));
    }

    #[test]
    fn 縦横を入れ替えた面のぼかしは入れ替えた結果とビットまで同じになる() {
        let (width, height) = (23, 11);
        let plane = noise(width, height);
        let alpha: Vec<f32> = noise(width, height)
            .iter()
            .map(|v| (v * 3.0).min(1.0))
            .collect();
        let swapped_plane = transposed(&plane, width, height);
        let swapped_alpha = transposed(&alpha, width, height);

        let normal = weighted_blur(Grid { height, width }, &alpha, &[&plane], 3.3);
        let swapped = weighted_blur(
            Grid {
                height: width,
                width: height,
            },
            &swapped_alpha,
            &[&swapped_plane],
            3.3,
        );

        assert_eq!(swapped[0], transposed(&normal[0], width, height));
    }

    #[test]
    fn 透明な画素の値は混ざらない() {
        let grid = Grid {
            height: 1,
            width: 9,
        };
        let plane = [1.0_f32, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let alpha = [1.0_f32, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let flipped = [1.0_f32, 1.0, 1.0, 1.0, 9.0, 9.0, 9.0, 9.0, 9.0];

        let blurred = weighted_blur(grid, &alpha, &[&plane], 2.0);
        let other = weighted_blur(grid, &alpha, &[&flipped], 2.0);

        assert!(blurred[0][..4].iter().all(|v| (v - 1.0).abs() < 1e-5));
        assert_eq!(blurred[0][..4], other[0][..4]);
    }

    #[test]
    fn まわりが全部透明な画素は元の値のまま() {
        let grid = Grid {
            height: 1,
            width: 4,
        };

        let blurred = weighted_blur(grid, &[0.0; 4], &[&[0.1, 0.2, 0.3, 0.4]], 1.0);

        assert_eq!(blurred[0], [0.1, 0.2, 0.3, 0.4]);
    }
}
