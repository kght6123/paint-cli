// paint stroke の線の被覆率（DESIGN §4・§5「1. paint stroke」）。折れ線と太さの列から、ぼかし付きの被覆率マスクを作る。
// 直線ごとに、画素の中心から芯までの距離 d と、そこでの半径 r から clamp(min(r, d + 0.5) − max(−r, d − 0.5), 0, 1) を求め、全部の直線での最大を取る（重なっても濃くならない）。
// ここは計算だけ。範囲・ぼかし・大きさの上限は region.rs の shape_mask に任せる。

use crate::region::{MAX_COORD, Mask, Point, RegionError, shape_mask};
use std::iter::once;

// 太さ（直径、px）の上限。
pub const MAX_WIDTH: f64 = 1000.0;

// 直線ごとに調べる四角の画素数の合計の上限（2^28）。
const MAX_WORK_PIXELS: i64 = 1 << 28;

// 線のマスクを作れなかった理由。どれも、頼み方が悪い（入力の誤り）ことを表す。
#[derive(Debug, Eq, PartialEq)]
pub enum StrokeError {
    InvalidPoints,
    InvalidWidth,
    Region(RegionError),
    TooHeavy,
}

// 太さが一定の 1 本の直線（太さの変わり目で切った 1 区間）。a から b まで、半径は ra から rb へ直線で変わる。
#[derive(Clone, Copy)]
struct Piece {
    a: Point,
    b: Point,
    ra: f64,
    rb: f64,
}

// RegionError は ? でそのまま StrokeError にできる。
impl From<RegionError> for StrokeError {
    fn from(error: RegionError) -> Self {
        Self::Region(error)
    }
}

/// 折れ線 points と太さ widths から、線の被覆率マスクを、幅 width・高さ height の画像の上に作る。
/// 太さ（直径、px）は、折れ線の長さを等分した位置に順に当て、間は直線でつなぐ。変わり目には直線の切れ目を入れる。端は丸い。点が 1 つなら、丸い点（太さは 1 個だけ）。
/// 被覆率は、直線ごとの値の最大。feather はガウスの σ（px）で、範囲の外は厳密に 0。
/// # Errors
/// 点が無い・有限でない・座標が大きすぎるとき、太さが 0 以上 `MAX_WIDTH` 以下でない・全部 0・無いとき、点が 1 つで太さが 2 個以上のとき、feather が不正なとき、範囲が大きすぎるとき、調べる画素数の合計が 2^28 を超えるとき。
pub fn stroke_mask(
    points: &[Point],
    widths: &[f64],
    feather: f64,
    width: u32,
    height: u32,
) -> Result<Mask, StrokeError> {
    let radii = radii_of(points, widths)?;
    let pieces = split(points, &radii);
    let bbox = pieces
        .iter()
        .map(piece_rect)
        .fold([i64::MAX, i64::MAX, i64::MIN, i64::MIN], |u, r| {
            merge(u, r, i64::min, i64::max)
        });

    shape_mask(bbox, feather, (width, height), |window| {
        paint(&pieces, window)
    })
}

// 点と太さを確かめて、半径（太さの半分）の列にする。太さが 1 つだけなら、同じ半径を 2 つ並べる（始まりと終わり）。
fn radii_of(points: &[Point], widths: &[f64]) -> Result<Vec<f64>, StrokeError> {
    // NaN は範囲に入らないので、ここで断られる。
    let inside = |v: f64| (-MAX_COORD..=MAX_COORD).contains(&v);
    if points.is_empty() || points.iter().any(|p| !inside(p.0) || !inside(p.1)) {
        return Err(StrokeError::InvalidPoints);
    }
    // 空と全部 0 は合計が 0。NaN は範囲に入らない。1 つの点に書ける太さは 1 個だけ。
    if (points.len() == 1 && widths.len() > 1)
        || !widths.iter().all(|w| (0.0..=MAX_WIDTH).contains(w))
        || widths.iter().sum::<f64>() == 0.0
    {
        return Err(StrokeError::InvalidWidth);
    }
    let mut radii: Vec<f64> = widths.iter().map(|w| w / 2.0).collect();
    radii.resize(radii.len().max(2), radii[0]);

    Ok(radii)
}

// 折れ線を、太さの変わり目（半径の列を、長さの等分に当てた位置）で切り、半径が直線で変わる区間に分ける。
// 長さが 0（点が 1 つ）なら、いちばん太い半径の、1 つの丸い点。
fn split(points: &[Point], radii: &[f64]) -> Vec<Piece> {
    let lengths: Vec<f64> = points
        .windows(2)
        .map(|pair| libm::hypot(pair[1].0 - pair[0].0, pair[1].1 - pair[0].1))
        .collect();
    let total: f64 = lengths.iter().sum();
    if total == 0.0 {
        let r = radii.iter().copied().fold(0.0, f64::max);
        return vec![Piece {
            a: points[0],
            b: points[0],
            ra: r,
            rb: r,
        }];
    }
    let starts: Vec<f64> = lengths
        .iter()
        .scan(0.0, |sum, length| {
            *sum += length;
            Some(*sum - length)
        })
        .collect();
    // 太さの間隔（長さ）。
    let step = total / (radii.len() - 1) as f64;
    // 長さ at の所の半径。区間は mid（区間の真ん中の長さ）で決める。切れ目の上でも、前後の区間で同じ値になる。
    let radius_at = |mid: f64, at: f64| {
        let i = ((mid / step).floor() as usize).min(radii.len() - 2);
        radii[i] + (at - i as f64 * step) / step * (radii[i + 1] - radii[i])
    };

    points
        .windows(2)
        .zip(lengths.iter().zip(&starts))
        .flat_map(|(pair, (length, start))| {
            // この直線の中（0〜1）にある、太さの変わり目の位置。長さ 0 の直線では NaN になり、取り除かれる。
            let cuts = (1..radii.len() - 1)
                .map(|i| (i as f64 * step - start) / length)
                .filter(|t| *t > 0.0 && *t < 1.0);
            let ts: Vec<f64> = once(0.0).chain(cuts).chain(once(1.0)).collect();
            let lerp = |t: f64| {
                (
                    pair[0].0 * (1.0 - t) + pair[1].0 * t,
                    pair[0].1 * (1.0 - t) + pair[1].1 * t,
                )
            };
            ts.windows(2)
                .map(|t| {
                    let (s0, s1) = (start + t[0] * length, start + t[1] * length);
                    let mid = (s0 + s1) / 2.0;
                    Piece {
                        a: lerp(t[0]),
                        b: lerp(t[1]),
                        ra: radius_at(mid, s0),
                        rb: radius_at(mid, s1),
                    }
                })
                .collect::<Vec<Piece>>()
        })
        .collect()
}

// 2 つの四角 [x0, y0, x1, y1] を合わせる。左上（x0, y0）は lo、右下（x1, y1）は hi で選ぶ（min と max なら、両方を含む四角。max と min なら、重なり）。
fn merge(a: [i64; 4], b: [i64; 4], lo: fn(i64, i64) -> i64, hi: fn(i64, i64) -> i64) -> [i64; 4] {
    [
        lo(a[0], b[0]),
        lo(a[1], b[1]),
        hi(a[2], b[2]),
        hi(a[3], b[3]),
    ]
}

// 直線 1 本が 0 でない被覆率を持ちうる画素の四角 [x0, y0, x1, y1]（x1 と y1 は含まない）。画素の中心が、芯から r + 0.5 より近い画素。
fn piece_rect(piece: &Piece) -> [i64; 4] {
    let reach = piece.ra.max(piece.rb);

    [
        (piece.a.0.min(piece.b.0) - reach - 1.0).floor() as i64,
        (piece.a.1.min(piece.b.1) - reach - 1.0).floor() as i64,
        (piece.a.0.max(piece.b.0) + reach).ceil() as i64,
        (piece.a.1.max(piece.b.1) + reach).ceil() as i64,
    ]
}

// 範囲 window の被覆率を、直線ごとの四角（window に切る）の中だけ調べて、最大を取って返す。調べる画素数の合計が上限を超えたら、何も作らずに断る。
fn paint(pieces: &[Piece], window: [i64; 4]) -> Result<Vec<f64>, StrokeError> {
    let rects: Vec<[i64; 4]> = pieces
        .iter()
        .map(|piece| merge(piece_rect(piece), window, i64::max, i64::min))
        .collect();
    let work: i64 = rects
        .iter()
        .map(|r| (r[2] - r[0]).max(0) * (r[3] - r[1]).max(0))
        .sum();
    if work > MAX_WORK_PIXELS {
        return Err(StrokeError::TooHeavy);
    }
    let columns = (window[2] - window[0]) as usize;
    let mut cover = vec![0.0_f64; columns * (window[3] - window[1]) as usize];
    for (piece, r) in pieces.iter().zip(&rects) {
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                let at = (y - window[1]) as usize * columns + (x - window[0]) as usize;
                cover[at] = cover[at].max(coverage(piece, x as f64 + 0.5, y as f64 + 0.5));
            }
        }
    }

    Ok(cover)
}

// 画素の中心 (cx, cy) の、直線 1 本での被覆率。芯は直線の線分で、そこから端の外へは丸くなる。半径は、芯の最も近い点での値。
fn coverage(piece: &Piece, cx: f64, cy: f64) -> f64 {
    let (dx, dy) = (piece.b.0 - piece.a.0, piece.b.1 - piece.a.1);
    let length2 = dx * dx + dy * dy;
    let t = if length2 > 0.0 {
        (((cx - piece.a.0) * dx + (cy - piece.a.1) * dy) / length2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (ex, ey) = (cx - (piece.a.0 + t * dx), cy - (piece.a.1 + t * dy));
    let d = libm::sqrt(ex * ex + ey * ey);
    let r = piece.ra + t * (piece.rb - piece.ra);

    (r.min(d + 0.5) - (-r).max(d - 0.5)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::{MAX_WIDTH, StrokeError, stroke_mask};
    use crate::curve::curve_points;
    use crate::region::{Mask, RegionError};
    use std::f64::consts::PI;

    // 画像の全部の画素の被覆率の合計（塗った面積）。
    fn area(mask: &Mask, width: u32, height: u32) -> f64 {
        (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| mask.get(x, y))
            .sum()
    }

    // 画像の全部の画素の被覆率の最大。
    fn peak(mask: &Mask, width: u32, height: u32) -> f64 {
        (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| mask.get(x, y))
            .fold(0.0, f64::max)
    }

    // 太さ一定・ぼかし 0 の線の面積が、長さ × 太さ + 円の面積と 1% 以内か確かめる。
    fn assert_area(a: (f64, f64), b: (f64, f64), thickness: f64) {
        let mask = stroke_mask(&[a, b], &[thickness], 0.0, 200, 150).expect("作れる");
        let length = libm::hypot(b.0 - a.0, b.1 - a.1);
        let expected = length * thickness + PI * (thickness / 2.0) * (thickness / 2.0);

        let got = area(&mask, 200, 150);

        assert!(
            (got - expected).abs() <= expected * 0.01,
            "太さ {thickness}: 面積 {got}、理論 {expected}"
        );
    }

    #[test]
    fn 太さ一定でぼかし0の線の面積は長さ掛ける太さと円の面積の1パーセント以内になる() {
        assert_area((20.5, 60.5), (150.5, 60.5), 10.0);
        assert_area((20.0, 30.0), (160.0, 110.0), 6.0);
        assert_area((30.3, 20.7), (120.1, 90.9), 25.0);
    }

    #[test]
    fn 太さ1pxより細い線も細さに合わせた面積になる() {
        assert_area((20.5, 60.5), (150.5, 60.5), 0.5);
        assert_area((20.0, 30.0), (160.0, 110.0), 0.5);
        assert_area((20.0, 30.0), (160.0, 110.0), 0.3);
        assert_area((20.2, 50.9), (170.0, 50.1), 0.8);
    }

    #[test]
    fn 曲線を割った折れ線の線も長さ掛ける太さと円の面積の1パーセント以内になる() {
        let curve = [(20.0, 100.0), (70.0, 30.0), (130.0, 120.0), (190.0, 40.0)];
        let line = curve_points(&curve).expect("曲線にできる");
        let length: f64 = line
            .windows(2)
            .map(|pair| libm::hypot(pair[1].0 - pair[0].0, pair[1].1 - pair[0].1))
            .sum();
        let mask = stroke_mask(&line, &[6.0], 0.0, 220, 150).expect("作れる");
        let expected = length * 6.0 + PI * 9.0;

        let got = area(&mask, 220, 150);

        assert!(
            (got - expected).abs() <= expected * 0.01,
            "面積 {got}、理論 {expected}"
        );
    }

    #[test]
    fn 点が2つなら直線を引く() {
        let mask = stroke_mask(&[(10.0, 10.5), (40.0, 10.5)], &[3.0], 0.0, 60, 20).expect("作れる");

        assert_eq!(mask.get(25, 10), 1.0);
        assert_eq!(mask.get(25, 8), 0.0);
        assert_eq!(mask.get(25, 13), 0.0);
        assert!(mask.get(25, 9) > 0.99);
    }

    #[test]
    fn 点が1つなら丸い点になる() {
        let mask = stroke_mask(&[(50.0, 50.0)], &[20.0], 0.0, 100, 100).expect("作れる");
        let expected = PI * 10.0 * 10.0;

        let got = area(&mask, 100, 100);

        assert!((got - expected).abs() <= expected * 0.01, "面積 {got}");
        assert!((mask.get(50, 50) - 1.0).abs() < 1e-12);
        assert!((mask.get(49, 49) - 1.0).abs() < 1e-12);
        assert_eq!(mask.get(50, 38), 0.0);
        assert_eq!(mask.get(61, 50), 0.0);
        // 上下左右がそろった円（真ん中が (50, 50)）。
        assert!((mask.get(45, 50) - mask.get(54, 50)).abs() < 1e-12);
        assert!((mask.get(50, 45) - mask.get(49, 54)).abs() < 1e-12);
    }

    #[test]
    fn 点が1つで太さが複数なら誤りになる() {
        let point = [(50.0, 50.0)];

        assert_eq!(
            stroke_mask(&point, &[2.0, 20.0], 0.0, 100, 100),
            Err(StrokeError::InvalidWidth)
        );
        assert!(stroke_mask(&point, &[20.0], 0.0, 100, 100).is_ok());
    }

    #[test]
    fn 太さは線の長さを等分した位置に順に当てて間をつなぐ() {
        // 長さ 100 の横線。太さ 2・10・2 なら、長さ 0・50・100 の所が 2・10・2 で、25 の所は 6（半径 3）。
        let points = [(10.0, 50.0), (110.0, 50.0)];
        let mask = stroke_mask(&points, &[2.0, 10.0, 2.0], 0.0, 130, 100).expect("作れる");

        // 真ん中（長さ 50）は半径 5。直線の切れ目の丸い端のぶん、0.97 くらいになる。
        assert!(mask.get(60, 54) > 0.95);
        assert_eq!(mask.get(60, 56), 0.0);
        assert_eq!(mask.get(35, 52), 1.0);
        assert_eq!(mask.get(35, 54), 0.0);
        assert!(mask.get(85, 52) > 0.95);
        assert_eq!(mask.get(85, 54), 0.0);
        assert!(mask.get(60, 45) > 0.95);
    }

    #[test]
    fn 太さの変わり目は点の位置と関係なく長さで決まり直線が切れる() {
        // 点は (0,50)・(20,50)・(100,50)。太さ 0・10・0 の真ん中は、長さ 50 の所（2 本目の直線の途中）。
        let points = [(0.0, 50.0), (20.0, 50.0), (100.0, 50.0)];
        let mask = stroke_mask(&points, &[0.0, 10.0, 0.0], 0.0, 110, 100).expect("作れる");

        assert!(mask.get(49, 54) > 0.95);
        assert_eq!(mask.get(49, 56), 0.0);
        // 点 (20, 50) は長さ 20 の所で、太さは 10 の 40%（半径 2）。
        assert!(mask.get(20, 52) < 0.1);
        assert_eq!(mask.get(20, 53), 0.0);
        assert!(mask.get(20, 51) > 0.99);
    }

    #[test]
    fn 折り返して自分に重なる線でも被覆率は1を超えず重なりで濃くならない() {
        // 右へ行って同じ道を左へ戻る。細い線（太さ 0.6）は、重なっても 0.6 のまま。
        let points = [(10.0, 20.5), (60.0, 20.5), (10.0, 20.5)];
        let mask = stroke_mask(&points, &[0.6], 0.0, 70, 40).expect("作れる");

        assert!((mask.get(30, 20) - 0.6).abs() < 1e-12);
        assert!(peak(&mask, 70, 40) <= 1.0);
    }

    #[test]
    fn 自己交差する線の交わる所でも被覆率は足されず最大になる() {
        // 太さ 0.6 の 2 本が (30.5, 30.5) で交わる。足すと 1.2 になる所が、0.6 のまま。
        let points = [(10.5, 10.5), (50.5, 50.5), (50.5, 10.5), (10.5, 50.5)];
        let mask = stroke_mask(&points, &[0.6], 0.0, 60, 60).expect("作れる");

        assert!(peak(&mask, 60, 60) <= 0.6 + 1e-9);
        assert!(mask.get(30, 30) > 0.5);
    }

    #[test]
    fn ぼかしても面積はほぼ変わらず範囲の外は厳密に0になる() {
        let points = [(30.0, 50.0), (80.0, 50.0)];
        let sharp = stroke_mask(&points, &[4.0], 0.0, 120, 100).expect("作れる");
        let soft = stroke_mask(&points, &[4.0], 2.0, 120, 100).expect("作れる");

        let (sharp_area, soft_area) = (area(&sharp, 120, 100), area(&soft, 120, 100));

        assert!((sharp_area - soft_area).abs() <= sharp_area * 0.01);
        assert!(soft.get(55, 50) > 0.6);
        assert!(soft.get(55, 53) < soft.get(55, 51));
        let bounds = soft.bounds().expect("範囲がある");
        assert!(bounds.y < 49 && bounds.y + bounds.height > 51);
        // 範囲（芯から、半径 + 画素の半分 + ぼかしの 3σ。四角いぼかしなので、縦と横それぞれ）の外は厳密に 0。
        for y in 0..100 {
            for x in 0..120 {
                let (dx, dy) = (
                    (f64::from(x) + 0.5 - 55.0).abs() - 25.0,
                    (f64::from(y) + 0.5 - 50.0).abs(),
                );
                if dx.max(0.0).max(dy) > 2.0 + 0.5 + 6.0 + 1.0 {
                    assert_eq!(soft.get(x, y), 0.0, "({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn 線の外の画素は0になる() {
        let mask =
            stroke_mask(&[(20.0, 20.5), (80.0, 20.5)], &[4.0], 0.0, 100, 40).expect("作れる");

        assert_eq!(mask.get(50, 10), 0.0);
        assert_eq!(mask.get(50, 30), 0.0);
        assert_eq!(mask.get(10, 20), 0.0);
        assert_eq!(mask.get(90, 20), 0.0);
        assert_eq!(mask.get(50, 20), 1.0);
        // 端は丸い。端の点の外側の画素は半径の中なら塗られる。
        assert_eq!(mask.get(81, 20), 1.0);
        assert_eq!(mask.get(83, 20), 0.0);
    }

    #[test]
    fn 画像の外にはみ出した線は画像の中の部分だけ塗られる() {
        let mask =
            stroke_mask(&[(-30.0, 10.5), (20.0, 10.5)], &[4.0], 0.0, 40, 20).expect("作れる");

        assert_eq!(mask.get(0, 10), 1.0);
        assert_eq!(mask.get(19, 10), 1.0);
        assert_eq!(mask.get(23, 10), 0.0);
    }

    #[test]
    fn 画像の完全に外にある線は何も塗らない() {
        let mask =
            stroke_mask(&[(-50.0, -50.0), (-20.0, -40.0)], &[4.0], 0.0, 40, 20).expect("作れる");

        assert_eq!(mask.bounds(), None);
        assert_eq!(mask.get(0, 0), 0.0);
    }

    #[test]
    fn 太さが全部0なら誤りになる() {
        let line = [(1.0, 1.0), (9.0, 9.0)];

        assert_eq!(
            stroke_mask(&line, &[0.0], 0.0, 20, 20),
            Err(StrokeError::InvalidWidth)
        );
        assert_eq!(
            stroke_mask(&line, &[0.0, 0.0, 0.0], 0.0, 20, 20),
            Err(StrokeError::InvalidWidth)
        );
        assert!(stroke_mask(&line, &[0.0, 4.0], 0.0, 20, 20).is_ok());
    }

    #[test]
    fn 太さが0から1000の外か有限でないか無いと誤りになる() {
        let line = [(1.0, 1.0), (9.0, 9.0)];

        for widths in [
            vec![-1.0],
            vec![MAX_WIDTH + 0.5],
            vec![f64::NAN],
            vec![f64::INFINITY],
            vec![3.0, -0.1],
            vec![],
        ] {
            assert_eq!(
                stroke_mask(&line, &widths, 0.0, 20, 20),
                Err(StrokeError::InvalidWidth),
                "{widths:?}"
            );
        }
        assert!(stroke_mask(&line, &[MAX_WIDTH], 0.0, 20, 20).is_ok());
    }

    #[test]
    fn 点が無いか有限でないか座標が大きすぎると誤りになる() {
        assert_eq!(
            stroke_mask(&[], &[3.0], 0.0, 20, 20),
            Err(StrokeError::InvalidPoints)
        );
        assert_eq!(
            stroke_mask(&[(f64::NAN, 1.0)], &[3.0], 0.0, 20, 20),
            Err(StrokeError::InvalidPoints)
        );
        assert_eq!(
            stroke_mask(&[(1.0, 2.0), (2.0e9, 1.0)], &[3.0], 0.0, 20, 20),
            Err(StrokeError::InvalidPoints)
        );
    }

    #[test]
    fn ぼかしの値が不正なら誤りになる() {
        let line = [(1.0, 1.0), (9.0, 9.0)];

        assert_eq!(
            stroke_mask(&line, &[3.0], -1.0, 20, 20),
            Err(StrokeError::Region(RegionError::InvalidFeather))
        );
        assert_eq!(
            stroke_mask(&line, &[3.0], f64::NAN, 20, 20),
            Err(StrokeError::Region(RegionError::InvalidFeather))
        );
    }

    #[test]
    fn 直線ごとの四角の画素数の合計が上限の2の28乗を超えると誤りになる() {
        // 画像の端から端までの斜めの線を、行ったり来たりする。1 本の四角は約 1,600 万画素で、18 本で 2^28 を超える。
        let points: Vec<(f64, f64)> = (0..19)
            .map(|i| {
                if i % 2 == 0 {
                    (0.0, 0.0)
                } else {
                    (4000.0, 4000.0)
                }
            })
            .collect();

        let heavy = stroke_mask(&points, &[2.0], 0.0, 4096, 4096);

        assert_eq!(heavy, Err(StrokeError::TooHeavy));
    }
}
