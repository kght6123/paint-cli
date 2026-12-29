// 曲線の計算（DESIGN §4・§5「曲線」）。点を全部通る centripetal Catmull-Rom を、3 次ベジェに直し、直線に割った折れ線にする。
// stroke・smudge・region add --smooth で同じ関数を使う。曲線と折れ線のずれは 0.05px 以下。
// ここは計算だけ。平方根は libm（環境によらず同じ結果）。

use crate::region::{MAX_COORD, Point};
use std::array::from_fn;
use std::iter::once;

// 点の数の上限。
pub const MAX_POINTS: usize = 1000;

// 曲線と折れ線のずれの上限（px）。直線の数 n の式に使う。
const TOLERANCE: f64 = 0.05;

// 曲線にできなかった理由。どれも、頼み方が悪い（入力の誤り）ことを表す。
#[derive(Debug, Eq, PartialEq)]
pub enum CurveError {
    DuplicatePoint,
    NotFinite,
    OutOfRange,
    TooFewPoints,
    TooManyPoints,
}

/// 点を全部通る、閉じない曲線を、折れ線にして返す。点が 1 つなら 1 点、2 つなら直線（2 点）。両端の向こうには、隣の点を折り返した点（2×端 − 隣）を置いて計算する。
/// # Errors
/// 点が無い・1,000 個を超える・有限でない・座標が大きすぎる・続けて同じ点があるとき。
pub fn curve_points(points: &[Point]) -> Result<Vec<Point>, CurveError> {
    let points = checked(points, 1)?;
    if points.len() < 3 {
        return Ok(points.to_vec());
    }
    let last = points.len() - 1;
    let all: Vec<Point> = once(reflect(points[0], points[1]))
        .chain(points.iter().copied())
        .chain(once(reflect(points[last], points[last - 1])))
        .collect();

    Ok(flatten(
        (0..last).map(|i| from_fn(|k| all[i + k])),
        points[0],
    ))
}

/// 点を順に全部通る、閉じた曲線（輪）を、折れ線にして返す。最後の点から最初の点への区間も曲線にする。返す点の列は、最初の点を最後に繰り返さない（多角形として閉じる）。
/// # Errors
/// 点が 3 個未満・1,000 個を超える・有限でない・座標が大きすぎる・続けて同じ点（最後と最初も）があるとき。
pub fn closed_curve_points(points: &[Point]) -> Result<Vec<Point>, CurveError> {
    let points = checked(points, 3)?;
    let n = points.len();
    if points[0] == points[n - 1] {
        return Err(CurveError::DuplicatePoint);
    }
    let quads = (0..n).map(|i| from_fn(|k| points[(i + n + k - 1) % n]));
    let mut ring = flatten(quads, points[0]);
    ring.pop();

    Ok(ring)
}

// 点の列を確かめる。min は、必要な点の数の下限。
fn checked(points: &[Point], min: usize) -> Result<&[Point], CurveError> {
    if points.len() < min {
        return Err(CurveError::TooFewPoints);
    }
    if points.len() > MAX_POINTS {
        return Err(CurveError::TooManyPoints);
    }
    if points.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
        return Err(CurveError::NotFinite);
    }
    if points.iter().any(|p| p.0.abs().max(p.1.abs()) > MAX_COORD) {
        return Err(CurveError::OutOfRange);
    }
    if points.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(CurveError::DuplicatePoint);
    }

    Ok(points)
}

// 端の点 end の向こうに置く点（2×端 − 隣）。
fn reflect(end: Point, next: Point) -> Point {
    (2.0 * end.0 - next.0, 2.0 * end.1 - next.1)
}

// 区間ごと（前後の点つき）の 4 点を、折れ線の点にして、first のあとにつなぐ。
fn flatten(quads: impl Iterator<Item = [Point; 4]>, first: Point) -> Vec<Point> {
    once(first).chain(quads.flat_map(segment)).collect()
}

// 4 点（p0, p1, p2, p3）の、p1 から p2 までの区間を、3 次ベジェにして n 個の直線に割る。始まりの p1 は含めず、終わりの p2 は含める。
fn segment(quad: [Point; 4]) -> Vec<Point> {
    let [b0, b1, b2, b3] = bezier(quad);
    // 3 つの点の曲がり具合 |a − 2m + c|。
    let bend =
        |a: Point, m: Point, c: Point| libm::hypot(a.0 - 2.0 * m.0 + c.0, a.1 - 2.0 * m.1 + c.1);
    let d = bend(b0, b1, b2).max(bend(b1, b2, b3));
    let n = (libm::ceil(libm::sqrt(0.75 * d / TOLERANCE)) as usize).max(1);

    (1..=n)
        .map(|k| at([b0, b1, b2, b3], k as f64 / n as f64))
        .collect()
}

// centripetal（間隔は距離の平方根）の Catmull-Rom の p1 から p2 までを、同じ曲線の 3 次ベジェの制御点にする。
fn bezier([p0, p1, p2, p3]: [Point; 4]) -> [Point; 4] {
    [p1, handle(p0, p1, p2), handle(p3, p2, p1), p2]
}

// 点 mid から、next へ向かうベジェの制御点。prev は mid の反対側の隣。
// 間隔 d は距離の平方根なので d² は距離そのもの。制御点 = mid + (d_in²·(next − mid) + d_out²·(mid − prev)) / (3·d_in·(d_in + d_out))。
fn handle(prev: Point, mid: Point, next: Point) -> Point {
    let l_in = libm::hypot(mid.0 - prev.0, mid.1 - prev.1);
    let l_out = libm::hypot(next.0 - mid.0, next.1 - mid.1);
    let (d_in, d_out) = (libm::sqrt(l_in), libm::sqrt(l_out));
    let scale = 3.0 * d_in * (d_in + d_out);

    (
        mid.0 + (l_in * (next.0 - mid.0) + l_out * (mid.0 - prev.0)) / scale,
        mid.1 + (l_in * (next.1 - mid.1) + l_out * (mid.1 - prev.1)) / scale,
    )
}

// 3 次ベジェの、割合 t（0〜1）の点。
fn at([b0, b1, b2, b3]: [Point; 4], t: f64) -> Point {
    let u = 1.0 - t;
    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];

    (
        w[0] * b0.0 + w[1] * b1.0 + w[2] * b2.0 + w[3] * b3.0,
        w[0] * b0.1 + w[1] * b1.1 + w[2] * b2.1 + w[3] * b3.1,
    )
}

#[cfg(test)]
mod tests {
    use super::{CurveError, MAX_POINTS, closed_curve_points, curve_points};
    use crate::region::Point;

    // 基準の曲線。Barry-Goldman の式（centripetal の Catmull-Rom を、線形補間だけで求める別の計算）で、4 点の真ん中の区間の割合 s（0〜1）の点を返す。
    fn reference(quad: [Point; 4], s: f64) -> Point {
        let knot = |a: Point, b: Point| libm::sqrt(libm::hypot(b.0 - a.0, b.1 - a.1));
        let t1 = knot(quad[0], quad[1]);
        let t2 = t1 + knot(quad[1], quad[2]);
        let t3 = t2 + knot(quad[2], quad[3]);
        let t0 = 0.0;
        let t = t1 + s * (t2 - t1);
        let mix = |a: Point, b: Point, ta: f64, tb: f64| {
            let w = (t - ta) / (tb - ta);
            (a.0 * (1.0 - w) + b.0 * w, a.1 * (1.0 - w) + b.1 * w)
        };
        let a1 = mix(quad[0], quad[1], t0, t1);
        let a2 = mix(quad[1], quad[2], t1, t2);
        let a3 = mix(quad[2], quad[3], t2, t3);
        let b1 = mix(a1, a2, t0, t2);
        let b2 = mix(a2, a3, t1, t3);

        mix(b1, b2, t1, t2)
    }

    // 点 p から線分 a-b までの距離。
    fn distance_to_segment(p: Point, a: Point, b: Point) -> f64 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);

        libm::hypot(p.0 - (a.0 + t * dx), p.1 - (a.1 + t * dy))
    }

    // 基準の曲線の点から、折れ線までの距離の最大。quads は、区間ごとの 4 点。
    fn max_gap(polyline: &[Point], quads: &[[Point; 4]]) -> f64 {
        let mut gap: f64 = 0.0;
        for quad in quads {
            for k in 0..=500 {
                let p = reference(*quad, f64::from(k) / 500.0);
                let near = polyline
                    .windows(2)
                    .map(|pair| distance_to_segment(p, pair[0], pair[1]))
                    .fold(f64::INFINITY, f64::min);
                gap = gap.max(near);
            }
        }
        gap
    }

    // 閉じない曲線の区間ごとの 4 点（両端は 2×端 − 隣）。
    fn open_quads(points: &[Point]) -> Vec<[Point; 4]> {
        let n = points.len();
        let mut all = vec![(
            2.0 * points[0].0 - points[1].0,
            2.0 * points[0].1 - points[1].1,
        )];
        all.extend_from_slice(points);
        all.push((
            2.0 * points[n - 1].0 - points[n - 2].0,
            2.0 * points[n - 1].1 - points[n - 2].1,
        ));
        all.windows(4).map(|w| [w[0], w[1], w[2], w[3]]).collect()
    }

    // 閉じた輪の区間ごとの 4 点。
    fn closed_quads(points: &[Point]) -> Vec<[Point; 4]> {
        let n = points.len();
        (0..n)
            .map(|i| {
                [
                    points[(i + n - 1) % n],
                    points[i],
                    points[(i + 1) % n],
                    points[(i + 2) % n],
                ]
            })
            .collect()
    }

    // 曲がり具合のちがう点の並び（間隔がばらばら、急な折れ曲がり、大きさのちがい）。
    fn samples() -> Vec<Vec<Point>> {
        vec![
            vec![
                (0.0, 0.0),
                (100.0, 0.0),
                (100.0, 100.0),
                (30.0, 60.0),
                (80.0, 10.0),
                (0.0, 100.0),
            ],
            vec![
                (0.0, 0.0),
                (1.0, 0.5),
                (50.0, 30.0),
                (52.0, 31.0),
                (300.0, 0.0),
                (10.0, 200.0),
            ],
            vec![(0.0, 0.0), (1000.0, 10.0), (1500.0, 900.0), (100.0, 1000.0)],
            vec![(5.0, 5.0), (6.0, 5.0), (6.0, 6.0)],
        ]
    }

    #[test]
    fn 点が1つなら1点だけを返す() {
        assert_eq!(curve_points(&[(3.0, 4.0)]), Ok(vec![(3.0, 4.0)]));
    }

    #[test]
    fn 点が2つならただの直線になる() {
        let line = curve_points(&[(0.0, 0.0), (10.0, 5.0)]);

        assert_eq!(line, Ok(vec![(0.0, 0.0), (10.0, 5.0)]));
    }

    #[test]
    fn 点が無いと誤りになる() {
        assert_eq!(curve_points(&[]), Err(CurveError::TooFewPoints));
    }

    #[test]
    fn 点は1000個まで使え1001個は誤りになる() {
        let many = |count: usize| -> Vec<Point> {
            (0..count).map(|i| (i as f64, (i % 7) as f64)).collect()
        };

        assert!(curve_points(&many(MAX_POINTS)).is_ok());
        assert_eq!(
            curve_points(&many(MAX_POINTS + 1)),
            Err(CurveError::TooManyPoints)
        );
        assert!(closed_curve_points(&many(MAX_POINTS)).is_ok());
        assert_eq!(
            closed_curve_points(&many(MAX_POINTS + 1)),
            Err(CurveError::TooManyPoints)
        );
    }

    #[test]
    fn 続けて同じ点があると誤りになる() {
        let a = (0.0, 0.0);
        let b = (5.0, 5.0);
        let c = (9.0, 1.0);

        assert_eq!(curve_points(&[a, a]), Err(CurveError::DuplicatePoint));
        assert_eq!(curve_points(&[a, b, b, c]), Err(CurveError::DuplicatePoint));
        assert_eq!(
            closed_curve_points(&[a, b, b, c]),
            Err(CurveError::DuplicatePoint)
        );
        // 続けてでなければ、同じ点があってもよい。
        assert!(curve_points(&[a, b, c, a]).is_ok());
    }

    #[test]
    fn 閉じた輪は最後と最初が同じ点でも誤りになる() {
        let ring = [(0.0, 0.0), (5.0, 5.0), (9.0, 1.0), (0.0, 0.0)];

        assert_eq!(closed_curve_points(&ring), Err(CurveError::DuplicatePoint));
    }

    #[test]
    fn 閉じた輪は3点未満だと誤りになる() {
        let two = [(0.0, 0.0), (5.0, 5.0)];

        assert_eq!(closed_curve_points(&two), Err(CurveError::TooFewPoints));
    }

    #[test]
    fn 有限でない点と大きすぎる座標は誤りになる() {
        let ok = (1.0, 1.0);

        assert_eq!(
            curve_points(&[ok, (f64::NAN, 0.0)]),
            Err(CurveError::NotFinite)
        );
        assert_eq!(
            curve_points(&[ok, (0.0, f64::INFINITY)]),
            Err(CurveError::NotFinite)
        );
        assert_eq!(
            curve_points(&[ok, (1.0e9 + 1.0, 0.0)]),
            Err(CurveError::OutOfRange)
        );
        assert_eq!(curve_points(&[(-1.0e9, 1.0e9)]), Ok(vec![(-1.0e9, 1.0e9)]));
    }

    #[test]
    fn 閉じない曲線は書いた点を順に全部通る() {
        for points in samples() {
            let line = curve_points(&points).expect("曲線にできる");
            let mut from = 0;

            for point in &points {
                let found = line[from..].iter().position(|p| p == point);
                assert!(found.is_some(), "{point:?} を通らない");
                from += found.unwrap_or(0);
            }
            assert_eq!(line.first(), points.first());
            assert_eq!(line.last(), points.last());
        }
    }

    #[test]
    fn 閉じた輪は書いた点を順に全部通り最初の点を繰り返さない() {
        for points in samples() {
            let ring = closed_curve_points(&points).expect("輪にできる");
            let mut from = 0;

            for point in &points {
                let found = ring[from..].iter().position(|p| p == point);
                assert!(found.is_some(), "{point:?} を通らない");
                from += found.unwrap_or(0);
            }
            assert_eq!(ring.first(), points.first());
            assert_ne!(ring.last(), points.first());
        }
    }

    #[test]
    fn 閉じない曲線と基準の曲線のずれは005px以下() {
        for points in samples() {
            let line = curve_points(&points).expect("曲線にできる");

            let gap = max_gap(&line, &open_quads(&points));

            assert!(gap <= 0.05, "ずれ {gap}");
        }
    }

    #[test]
    fn 閉じた輪と基準の曲線のずれは005px以下() {
        for points in samples() {
            let mut ring = closed_curve_points(&points).expect("輪にできる");
            // 最後の区間（最後の点から最初の点）も比べるため、最初の点を足して折れ線として閉じる。
            ring.push(points[0]);

            let gap = max_gap(&ring, &closed_quads(&points));

            assert!(gap <= 0.05, "ずれ {gap}");
        }
    }

    #[test]
    fn 一直線に並んだ点は間隔がばらばらでも直線から行きすぎない() {
        let points = [
            (0.0, 0.0),
            (1.0, 0.0),
            (10.0, 0.0),
            (11.0, 0.0),
            (40.0, 0.0),
        ];

        let line = curve_points(&points).expect("曲線にできる");

        for pair in line.windows(2) {
            assert_eq!(pair[0].1, 0.0);
            assert!(pair[0].0 <= pair[1].0, "{pair:?}");
        }
        assert!(line.iter().all(|p| (0.0..=40.0).contains(&p.0)));
    }

    #[test]
    fn 等間隔に並んだ3点の端は折り返した点で計算され直線になる() {
        let line = curve_points(&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)]).expect("曲線にできる");

        assert!(line.iter().all(|p| p.1 == 0.0));
        assert_eq!(line.len(), 3);
    }
}
