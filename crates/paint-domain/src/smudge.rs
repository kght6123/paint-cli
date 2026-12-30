// paint smudge の計算（DESIGN §4・§5 の「4. paint smudge」）。曲線に沿って筆を進め、運んでいる色で絵を引きのばす。ここは計算だけ。
// 筆の位置は曲線を 0.5px 以下で刻んで画素に切り下げたもの。筆の位置 (ix, iy) の中心は (ix + 0.5, iy + 0.5)。四角の中の画素 (dx, dy) は、筆の位置からの整数のずれで数える。
// 運んでいる色は、筆の四角の画素ごとに 1 つ持つ。始まりは、各画素がその下の操作の前の絵の色をそのまま持つ（設計書の「筆の下の色を拾う」を画素ごとに読んだ。w で平均した 1 色にしないので、一色の上では運ぶ色が元の値そのもので、バイトまで変わらない）。
// 計算は f32 のリニア・premultiplied。最後に 1 回だけ straight alpha の sRGB 8bit に丸め、値が変わらなかった画素は元のバイトのままにする。

use crate::color::{linear_table, linear_to_srgb};
use crate::curve::{CurveError, curve_points};
use crate::image::{Image, ImageError};
use crate::region::Point;
use std::array::from_fn;

// 筆の太さ（直径、px）の下限と上限。
const MIN_WIDTH: f64 = 1.0;
const MAX_WIDTH: f64 = 500.0;
// 曲線を刻む間隔の上限（px）。
const STEP: f64 = 0.5;
// 筆の濃さが 1 のまま続く内側の割合の残り。(1 − ρ) / 0.5 の 0.5。
const FALLOFF: f64 = 0.5;
// 計算の量の上限。筆の位置の数 × 筆の四角の画素数。
const MAX_WORK: usize = 1 << 30;

// 赤・緑・青・透明度の順の、線形・premultiplied の 1 画素。
type Px = [f32; 4];
// 筆の位置（画素）と、前に使った筆の位置からそこまでの、曲線上の長さ d（px。飛ばした刻みの分も足す）。
type Stop = ((i64, i64), f64);

// smudge を作れなかった理由。Curve は曲線にできない（点が 2 つ未満、有限でないなど）、StrengthOutOfRange・WidthOutOfRange は範囲の外か NaN、TooHeavy は計算の量が上限を超える、Image は、できた画像を作れなかった内部の誤り。
#[derive(Debug, Eq, PartialEq)]
pub enum SmudgeError {
    Curve(CurveError),
    Image(ImageError),
    StrengthOutOfRange,
    TooHeavy,
    WidthOutOfRange,
}

// 筆。四角の一辺は 2 × radius + 1 画素。weights は、四角の画素ごとの濃さ w（上の行から、左から右）。
struct Brush {
    radius: i64,
    side: usize,
    weights: Vec<f32>,
}

// 操作の前の絵。範囲の外は、いちばん近い縁の画素の色。
struct Source<'a> {
    image: &'a Image,
    table: [f32; 256],
}

// 1 回のなでる計算に要るものをまとめたもの。
struct Smudger<'a> {
    brush: Brush,
    source: Source<'a>,
    strength: f32,
    width: f64,
}

impl Brush {
    // 濃さが 0 より大きい画素を、(weights の番号, 筆の位置からの dx, dy, w) で返す。
    fn cells(&self) -> impl Iterator<Item = (usize, i64, i64, f32)> + '_ {
        self.weights
            .iter()
            .enumerate()
            .filter(|(_, weight)| **weight > 0.0)
            .map(|(index, weight)| {
                let (dx, dy) = self.offset(index);
                (index, dx, dy, *weight)
            })
    }

    // weights の番号の画素の、筆の位置からのずれ (dx, dy)。
    fn offset(&self, index: usize) -> (i64, i64) {
        let side = i64::try_from(self.side).unwrap_or(i64::MAX);
        let at = i64::try_from(index).unwrap_or(i64::MAX);
        (at % side - self.radius, at / side - self.radius)
    }

    // 太さから、筆の四角の一辺（画素）。半径（太さの半分）を切り上げた画素数の 2 倍 + 1。
    fn side_of(width: f64) -> usize {
        (2 * (width / 2.0).ceil() as usize) + 1
    }

    // 太さから筆を作る。画素の中心どうしの距離 ρ（半径で割る）から、u = clamp((1 − ρ) / 0.5, 0, 1)、w = u²(3 − 2u)。
    fn new(width: f64) -> Self {
        let radius = (width / 2.0).ceil() as i64;
        let side = Self::side_of(width);
        let weights = (-radius..=radius)
            .flat_map(|dy| (-radius..=radius).map(move |dx| (dx, dy)))
            .map(|(dx, dy)| {
                let rho = libm::sqrt((dx * dx + dy * dy) as f64) / (width / 2.0);
                let u = ((1.0 - rho) / FALLOFF).clamp(0.0, 1.0);
                (u * u * (3.0 - 2.0 * u)) as f32
            })
            .collect();
        Self {
            radius,
            side,
            weights,
        }
    }
}

impl Source<'_> {
    // 画素 (x, y) の色。範囲の外は、いちばん近い縁の画素。
    fn at(&self, x: i64, y: i64) -> Px {
        let (width, height) = self.size();
        let offset = ((y.clamp(0, height - 1) * width + x.clamp(0, width - 1)) as usize) * 4;
        let bytes = &self.image.pixels()[offset..offset + 4];
        let alpha = f32::from(bytes[3]) / 255.0;
        [
            self.table[usize::from(bytes[0])] * alpha,
            self.table[usize::from(bytes[1])] * alpha,
            self.table[usize::from(bytes[2])] * alpha,
            alpha,
        ]
    }

    // 画像の中の画素なら、画素の番号（上の行から、左から右）。
    fn index(&self, x: i64, y: i64) -> Option<usize> {
        let (width, height) = self.size();
        if x < 0 || y < 0 || x >= width || y >= height {
            return None;
        }
        Some((y * width + x) as usize)
    }

    fn size(&self) -> (i64, i64) {
        (
            i64::from(self.image.width()),
            i64::from(self.image.height()),
        )
    }
}

impl Smudger<'_> {
    // 筆を 1 つ進める。to へ、曲線上を d 進んだとして（d は、斜めの線でも刻みの分だけ伸びる）、運んでいる色を操作の前の絵へ strength^(4d/太さ) だけ残して近づけ、
    // できあがりの絵を、運んでいる色へ 1 − (1 − w)^(4d/太さ) だけ近づける。
    fn advance(&self, carried: &mut [Px], result: &mut [Px], to: (i64, i64), distance: f64) {
        let power = (4.0 * distance / self.width) as f32;
        let keep = libm::powf(self.strength, power);

        for (index, dx, dy, weight) in self.brush.cells() {
            let (x, y) = (to.0 + dx, to.1 + dy);
            let held = mix(self.source.at(x, y), carried[index], keep);
            let reach = self.source.index(x, y);
            carried[index] = held;
            if let Some(pixel) = reach {
                result[pixel] = mix(result[pixel], held, covered(weight, power));
            }
        }
    }

    // できあがりの絵を、8bit の画素列にする。値が変わらなかった画素は、元のバイトのまま。
    fn encode(&self, result: &[Px]) -> Vec<u8> {
        let width = usize::try_from(self.source.image.width()).unwrap_or(1);
        let mut bytes = self.source.image.pixels().to_vec();
        for (pixel, color) in result.iter().enumerate() {
            let (x, y) = (pixel % width, pixel / width);
            let before = self.source.at(x as i64, y as i64);
            if *color != before {
                bytes[pixel * 4..pixel * 4 + 4].copy_from_slice(&to_bytes(*color));
            }
        }
        bytes
    }

    // 始まりの位置で、筆の四角の各画素が、その下の（操作の前の絵の）色をそのまま運ぶ色にする。
    fn pickup(&self, at: (i64, i64)) -> Vec<Px> {
        (0..self.brush.side * self.brush.side)
            .map(|index| {
                let (dx, dy) = self.brush.offset(index);
                self.source.at(at.0 + dx, at.1 + dy)
            })
            .collect()
    }

    // 筆の位置を順にたどって、できあがりの絵（線形・premultiplied）を作る。
    fn smear(&self, stops: &[Stop]) -> Vec<Px> {
        let (width, height) = self.source.size();
        let mut result: Vec<Px> = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| self.source.at(x, y))
            .collect();
        let mut carried = stops
            .first()
            .map(|first| self.pickup(first.0))
            .unwrap_or_default();
        for (at, distance) in stops.iter().skip(1) {
            self.advance(&mut carried, &mut result, *at, *distance);
        }
        result
    }
}

// 筆の位置の並び。曲線の折れ線を長さ 0.5px 以下の等間隔に割り、画素に切り下げ、同じ画素が続けば飛ばす。
// 進んだ距離 d は、前に使った位置からの曲線上の長さ（刻みの長さを足したもの。飛ばした刻みの分も足す）。切り下げた位置どうしの距離（1 か √2）にすると、斜めの線が短くしか伸びないため。
fn brush_positions(curve: &[Point]) -> impl Iterator<Item = Stop> + '_ {
    curve
        .windows(2)
        .flat_map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            let length = libm::hypot(b.0 - a.0, b.1 - a.1);
            let steps = ((length / STEP).ceil() as u64).max(1);
            // 刻みの点と、次の刻みの点までの長さ。
            (0..steps).map(move |k| {
                let t = k as f64 / steps as f64;
                (
                    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t),
                    length / steps as f64,
                )
            })
        })
        .chain(curve.last().map(|end| (*end, 0.0)))
        .map(|((x, y), forward)| ((x.floor() as i64, y.floor() as i64), forward))
        .scan(
            (None, 0.0),
            |state: &mut (Option<(i64, i64)>, f64), (at, forward)| {
                let fresh = state.0 != Some(at);
                let distance = state.1;
                state.0 = Some(at);
                state.1 = if fresh { forward } else { distance + forward };
                Some(fresh.then_some((at, distance)))
            },
        )
        .flatten()
}

// 筆を作る。計算の量（筆の位置の数 × 筆の四角の画素数）が上限を超えるなら、筆の濃さの表を作る前に断る。上限を超えたところで数えるのをやめる。
fn checked_brush(curve: &[Point], width: f64) -> Result<Brush, SmudgeError> {
    let side = Brush::side_of(width);
    let limit = MAX_WORK / (side * side);
    if brush_positions(curve).take(limit + 1).count() > limit {
        return Err(SmudgeError::TooHeavy);
    }
    Ok(Brush::new(width))
}

// 点を曲線にする。2 点未満なら誤り（曲線の関数は、1 点ならそのまま 1 点を返す）。
fn checked_curve(points: &[Point]) -> Result<Vec<Point>, SmudgeError> {
    let curve = curve_points(points).map_err(SmudgeError::Curve)?;
    if curve.len() < 2 {
        return Err(SmudgeError::Curve(CurveError::TooFewPoints));
    }
    Ok(curve)
}

// 筆の濃さ w が、power = 4d/太さ の間に画素を近づける割合。1 − (1 − w)^power。
fn covered(weight: f32, power: f32) -> f32 {
    if weight >= 1.0 {
        return 1.0;
    }
    1.0 - libm::powf(1.0 - weight, power)
}

// from から to へ、amount だけ近づけた色。from + (to − from) × amount。
fn mix(from: Px, to: Px, amount: f32) -> Px {
    from_fn(|i| from[i] + (to[i] - from[i]) * amount)
}

// 線形・premultiplied の色を、straight alpha の sRGB 8bit にする。透明度が 0 に丸まる色は、0 のバイトにする。
fn to_bytes(color: Px) -> [u8; 4] {
    let alpha = color[3].clamp(0.0, 1.0);
    let alpha8 = (alpha * 255.0).round() as u8;
    if alpha8 == 0 {
        return [0, 0, 0, 0];
    }
    let channel = |value: f32| linear_to_srgb((value / alpha).clamp(0.0, 1.0));
    [
        channel(color[0]),
        channel(color[1]),
        channel(color[2]),
        alpha8,
    ]
}

/// 曲線に沿って筆を 1 回なでて、色を引きのばす。`points` は 2 つ以上（`curve_points` で曲線にする）。`width` は筆の直径（1〜500 px）、`strength` は 0 より大きく 1 以下。
/// 筆の半径の外の画素は、元のバイトのまま。
/// # Errors
/// 曲線にできないとき、`width` か `strength` が範囲の外か NaN のとき、計算の量が上限（筆の位置の数 × 筆の四角の画素数が 2^30）を超えるとき、画像を作れないとき。
pub fn smudge_image(
    image: &Image,
    points: &[Point],
    width: f64,
    strength: f64,
) -> Result<Image, SmudgeError> {
    if !(MIN_WIDTH..=MAX_WIDTH).contains(&width) {
        return Err(SmudgeError::WidthOutOfRange);
    }
    if strength.is_nan() || strength <= 0.0 || strength > 1.0 {
        return Err(SmudgeError::StrengthOutOfRange);
    }
    let curve = checked_curve(points)?;
    let brush = checked_brush(&curve, width)?;
    let smudger = Smudger {
        brush,
        source: Source {
            image,
            table: linear_table(),
        },
        strength: strength as f32,
        width,
    };
    let stops: Vec<Stop> = brush_positions(&curve).collect();
    let bytes = smudger.encode(&smudger.smear(&stops));

    Image::new(image.width(), image.height(), bytes).map_err(SmudgeError::Image)
}

#[cfg(test)]
mod tests {
    use super::{SmudgeError, smudge_image};
    use crate::curve::CurveError;
    use crate::image::Image;

    const RED: [u8; 4] = [200, 30, 30, 255];
    const BLUE: [u8; 4] = [30, 30, 200, 255];

    // 左の left_width 列が左の色、残りが右の色の画像。
    fn split(width: u32, height: u32, left_width: u32, left: [u8; 4], right: [u8; 4]) -> Image {
        let mut pixels = Vec::new();
        for _ in 0..height {
            for x in 0..width {
                pixels.extend_from_slice(if x < left_width { &left } else { &right });
            }
        }
        Image::new(width, height, pixels).expect("作れる")
    }

    // 画素ごとに色と透明度が違う画像。
    fn patterned(width: u32, height: u32) -> Image {
        let mut pixels = Vec::new();
        for index in 0..(width * height) {
            let value = u8::try_from(index * 37 % 251).unwrap_or(0);
            let alpha = [255, 255, 128, 255][usize::try_from(index % 4).unwrap_or(0)];
            pixels.extend_from_slice(&[value, 255 - value, 90, alpha]);
        }
        Image::new(width, height, pixels).expect("作れる")
    }

    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * image.width() + x) * 4) as usize;
        [
            image.pixels()[at],
            image.pixels()[at + 1],
            image.pixels()[at + 2],
            image.pixels()[at + 3],
        ]
    }

    // 変わった画素の (x, y) の一覧。
    fn changed(before: &Image, after: &Image) -> Vec<(u32, u32)> {
        let mut found = Vec::new();
        for y in 0..before.height() {
            for x in 0..before.width() {
                if pixel(before, x, y) != pixel(after, x, y) {
                    found.push((x, y));
                }
            }
        }
        found
    }

    // 始まり (10.5, 20.5) から、元の色との差（赤・緑・青・透明度のバイトの差の最大）が threshold 以上残る画素までの距離の最大。
    fn farthest(before: &Image, after: &Image, threshold: f64) -> f64 {
        changed(before, after)
            .iter()
            .filter(|&&(x, y)| {
                let (old, new) = (pixel(before, x, y), pixel(after, x, y));
                let gap = (0..4).map(|i| old[i].abs_diff(new[i])).max().unwrap_or(0);
                f64::from(gap) >= threshold
            })
            .map(|&(x, y)| libm::hypot(f64::from(x) - 10.0, f64::from(y) - 20.0))
            .fold(0.0, f64::max)
    }

    #[test]
    fn 一色の上では何も変わらない() {
        let colors = [
            RED,
            [10, 200, 90, 128],
            [0, 0, 0, 0],
            [50, 60, 70, 0],
            [255, 255, 255, 255],
            [77, 77, 77, 64],
            [255, 0, 128, 1],
        ];
        for color in colors {
            let image = split(30, 30, 30, color, color);
            let line = [(2.0, 3.0), (15.5, 20.0), (28.0, 9.0)];
            let out = smudge_image(&image, &line, 9.0, 0.7).expect("できる");
            assert_eq!(out, image);
        }
    }

    #[test]
    fn strengthが大きいほど遠くまで伸びる() {
        let image = split(128, 41, 12, RED, BLUE);
        let line = [(10.5, 20.5), (120.5, 20.5)];
        let weak = smudge_image(&image, &line, 9.0, 0.3).expect("できる");
        let strong = smudge_image(&image, &line, 9.0, 0.9).expect("できる");
        // 赤と青の差は最大 170。その 5% 以上、元の色との差が残る最も遠い画素で比べる。
        let threshold = 170.0 / 20.0;
        let near = farthest(&image, &weak, threshold);
        assert!(near > 3.0, "{near}");
        assert!(farthest(&image, &strong, threshold) > near + 20.0);
    }

    #[test]
    fn strengthが1なら始まりの色を最後まで運ぶ() {
        let image = split(80, 41, 20, RED, BLUE);
        let line = [(8.5, 20.5), (70.5, 20.5)];
        let out = smudge_image(&image, &line, 5.0, 1.0).expect("できる");
        assert_eq!(pixel(&out, 70, 20), RED);
        assert_eq!(pixel(&out, 45, 20), RED);
        assert_eq!(pixel(&out, 75, 20), BLUE);
    }

    #[test]
    fn 筆の半径の外は変化0() {
        let image = patterned(60, 40);
        let line = [(20.5, 20.5), (40.5, 20.5)];
        let out = smudge_image(&image, &line, 6.0, 0.8).expect("できる");
        let moved = changed(&image, &out);
        assert!(!moved.is_empty());
        for (x, y) in moved {
            // 線の芯（画素の中心 (20.5, 20.5)〜(40.5, 20.5)）から、半径 3 未満。
            let dx = (f64::from(x) + 0.5 - 30.5).abs() - 10.0;
            let dy = f64::from(y) - 20.0;
            assert!(libm::hypot(dx.max(0.0), dy) < 3.0, "({x}, {y})");
        }
    }

    #[test]
    fn 始まりで色が変わらない() {
        let image = patterned(30, 30);
        // 2 点とも同じ画素（10, 10）の中なので、筆の位置は 1 つだけ。拾うだけで、何も塗らない。
        let out = smudge_image(&image, &[(10.2, 10.2), (10.4, 10.3)], 9.0, 0.5).expect("できる");
        assert_eq!(out, image);
    }

    #[test]
    fn 画像の外に出る線でも縁の色で計算する() {
        let image = patterned(40, 10);
        let out = smudge_image(&image, &[(-20.0, 5.0), (60.0, 5.0)], 7.0, 0.8).expect("できる");
        let moved = changed(&image, &out);
        assert!(!moved.is_empty());
        assert!(moved.iter().all(|&(_, y)| (2..=8).contains(&y)));
        let outside = smudge_image(&image, &[(-100.0, -100.0), (-50.0, -100.0)], 7.0, 0.8);
        assert_eq!(outside.expect("できる"), image);
    }

    #[test]
    fn 誤りは種類ごとに返す() {
        let image = patterned(20, 20);
        let line = [(1.0, 1.0), (15.0, 15.0)];
        let run = |points: &[(f64, f64)], width: f64, strength: f64| {
            smudge_image(&image, points, width, strength)
        };
        assert_eq!(
            run(&[(1.0, 1.0)], 5.0, 0.5),
            Err(SmudgeError::Curve(CurveError::TooFewPoints))
        );
        for width in [0.0, 0.9, 501.0, f64::NAN] {
            assert_eq!(run(&line, width, 0.5), Err(SmudgeError::WidthOutOfRange));
        }
        for strength in [0.0, -0.5, 1.1, f64::NAN] {
            assert_eq!(
                run(&line, 5.0, strength),
                Err(SmudgeError::StrengthOutOfRange)
            );
        }
        assert!(run(&line, 1.0, 1.0).is_ok());
        assert!(run(&line, 500.0, 0.001).is_ok());
    }

    #[test]
    fn 計算の量が上限を超えたら誤り() {
        let image = patterned(10, 10);
        // 太さ 500 の四角は 501×501 画素。筆の位置が 4,277 を超えると 2^30 を超える。
        let long = [(0.0, 5.0), (5000.0, 5.0)];
        assert_eq!(
            smudge_image(&image, &long, 500.0, 0.5),
            Err(SmudgeError::TooHeavy)
        );
        let short = [(0.0, 5.0), (20.0, 5.0)];
        assert!(smudge_image(&image, &short, 500.0, 0.5).is_ok());
    }
}
