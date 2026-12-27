pub const MAX_COORD: f64 = 1e9;
pub const MAX_MASK_PIXELS: i64 = 1 << 25;

const HIT_COVERAGE: f64 = 0.5;
const HIT_TOLERANCE: f64 = 1e-9;
const MIN_DOUBLE_AREA: f64 = 1e-9;
const SNAP: f64 = 1e-9;

pub type Point = (f64, f64);

#[derive(Debug, Eq, PartialEq)]
pub enum RegionError {
    NotFinite,
    OutOfRange,
    TooFewPoints,
    TooLarge,
    ZeroArea,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bounds {
    pub height: u32,
    pub width: u32,
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    bounds: Option<Bounds>,
    values: Vec<f64>,
}

#[derive(Clone, Copy)]
struct Rect {
    x0: i64,
    x1: i64,
    y0: i64,
    y1: i64,
}

#[derive(Clone, Copy)]
struct Grid {
    height: f64,
    stride: usize,
    width: f64,
}

struct Plan {
    area2: f64,
    rect: Rect,
}

impl Mask {
    #[must_use]
    pub fn bounds(&self) -> Option<Bounds> {
        self.bounds
    }

    #[must_use]
    pub fn get(&self, x: u32, y: u32) -> f64 {
        let Some(bounds) = self.bounds else {
            return 0.0;
        };
        match (x.checked_sub(bounds.x), y.checked_sub(bounds.y)) {
            (Some(dx), Some(dy)) if dx < bounds.width && dy < bounds.height => {
                self.values[dy as usize * bounds.width as usize + dx as usize]
            }
            _ => 0.0,
        }
    }
}

impl Rect {
    fn intersect(self, other: Self) -> Option<Self> {
        let rect = Self {
            x0: self.x0.max(other.x0),
            x1: self.x1.min(other.x1),
            y0: self.y0.max(other.y0),
            y1: self.y1.min(other.y1),
        };
        (rect.x0 < rect.x1 && rect.y0 < rect.y1).then_some(rect)
    }

    fn pixels(self) -> i64 {
        self.width() * self.height()
    }

    fn height(self) -> i64 {
        self.y1 - self.y0
    }

    fn width(self) -> i64 {
        self.x1 - self.x0
    }
}

impl From<Rect> for Bounds {
    fn from(rect: Rect) -> Self {
        Self {
            height: rect.height() as u32,
            width: rect.width() as u32,
            x: rect.x0 as u32,
            y: rect.y0 as u32,
        }
    }
}

#[must_use]
pub fn is_hit(coverage: f64) -> bool {
    coverage >= HIT_COVERAGE - HIT_TOLERANCE
}

/// 多角形（閉じた図形。最後の点から最初の点へも辺がある）の被覆率マスクを、幅 width・高さ height の画像の上に作る。ぼかさない。
/// 被覆率は、画素の四角と多角形の重なりの面積の割合。値を持つ範囲は、多角形を囲む画素の範囲を画像の中に切ったもので、その外は厳密に 0。
/// 頂点の並びが時計回りでも反時計回りでも、同じマスクになる。辺が交わる図形は、重なりの数で数える（2 重に囲まれた所は 1 に収める。向きが逆の重なりは打ち消し合う）。
/// # Errors
/// 多角形が不正なとき（3 点未満、有限でない、座標が大きすぎる、面積 0）、範囲が `MAX_MASK_PIXELS` を超えるとき。
pub fn coverage_mask(polygon: &[Point], width: u32, height: u32) -> Result<Mask, RegionError> {
    let Some(plan) = plan(polygon, width, height)? else {
        return Ok(Mask {
            bounds: None,
            values: Vec::new(),
        });
    };
    let values = coverage(polygon, &plan);

    Ok(Mask {
        bounds: Some(Bounds::from(plan.rect)),
        values,
    })
}

fn spread(row: &mut [f64], d: f64, xa: f64, xb: f64) {
    let (x0, x1) = if xa < xb { (xa, xb) } else { (xb, xa) };
    let first = x0.floor() as usize;
    let end = x1.ceil() as usize;
    if end <= first + 1 {
        spread_narrow(row, d, first, 0.5 * (xa + xb) - x0.floor());
    } else {
        spread_wide(row, d, x0, x1);
    }
}

fn spread_narrow(row: &mut [f64], d: f64, first: usize, mid: f64) {
    row[first] += d - d * mid;
    row[first + 1] += d * mid;
}

fn spread_wide(row: &mut [f64], d: f64, x0: f64, x1: f64) {
    let first = x0.floor() as usize;
    let end = x1.ceil() as usize;
    let s = 1.0 / (x1 - x0);
    let left = x0 - x0.floor();
    let right = x1 - x1.ceil() + 1.0;
    let area_first = 0.5 * s * (1.0 - left) * (1.0 - left);
    let area_last = 0.5 * s * right * right;
    let area_second = s * (1.5 - left);
    let area_rest = area_second + (end as f64 - first as f64 - 3.0) * s;
    row[first] += d * area_first;
    if end == first + 2 {
        row[first + 1] += d * (1.0 - area_first - area_last);
    } else {
        row[first + 1] += d * (area_second - area_first);
        for cell in &mut row[first + 2..end - 1] {
            *cell += d * s;
        }
        row[end - 1] += d * (1.0 - area_rest - area_last);
    }
    row[end] += d * area_last;
}

fn add_line(acc: &mut [f64], grid: Grid, p: Point, q: Point) {
    if p.1 == q.1 {
        return;
    }
    let (dir, top, bottom) = if p.1 < q.1 { (1.0, p, q) } else { (-1.0, q, p) };
    let y_start = top.1.max(0.0);
    let y_end = bottom.1.min(grid.height);
    if y_start >= y_end {
        return;
    }
    let x_at = |y: f64| {
        let t = (y - top.1) / (bottom.1 - top.1);
        (top.0 + t * (bottom.0 - top.0)).clamp(0.0, grid.width)
    };
    for row in y_start.floor() as usize..y_end.ceil() as usize {
        let y0 = (row as f64).max(y_start);
        let y1 = (row as f64 + 1.0).min(y_end);
        let line = &mut acc[row * grid.stride..(row + 1) * grid.stride];
        spread(line, (y1 - y0) * dir, x_at(y0), x_at(y1));
    }
}

fn add_edge(acc: &mut [f64], grid: Grid, a: Point, b: Point) {
    let mut cuts: Vec<Point> = [0.0, grid.width]
        .into_iter()
        .filter(|bound| (a.0 - bound) * (b.0 - bound) < 0.0)
        .map(|bound| (bound, a.1 + (bound - a.0) / (b.0 - a.0) * (b.1 - a.1)))
        .collect();
    cuts.sort_by(|p, q| (p.0 - a.0).abs().total_cmp(&(q.0 - a.0).abs()));
    cuts.insert(0, a);
    cuts.push(b);
    for pair in cuts.windows(2) {
        add_line(acc, grid, pair[0], pair[1]);
    }
}

fn accumulate(polygon: &[Point], rect: Rect, grid: Grid) -> Vec<f64> {
    let mut acc = vec![0.0; grid.stride * rect.height() as usize];
    let origin = (rect.x0 as f64, rect.y0 as f64);
    let shifted: Vec<Point> = polygon
        .iter()
        .map(|point| (point.0 - origin.0, point.1 - origin.1))
        .collect();
    for (index, a) in shifted.iter().enumerate() {
        add_edge(&mut acc, grid, *a, shifted[(index + 1) % shifted.len()]);
    }
    acc
}

fn coverage(polygon: &[Point], plan: &Plan) -> Vec<f64> {
    let width = plan.rect.width() as usize;
    let grid = Grid {
        height: plan.rect.height() as f64,
        stride: width + 2,
        width: width as f64,
    };
    let sign = if plan.area2 > 0.0 { -1.0 } else { 1.0 };
    let acc = accumulate(polygon, plan.rect, grid);

    acc.chunks(grid.stride)
        .flat_map(|row| {
            row[..width].iter().scan(0.0, |sum, value| {
                *sum += value;
                Some(snap(*sum * sign))
            })
        })
        .collect()
}

fn snap(value: f64) -> f64 {
    if value < SNAP { 0.0 } else { value.min(1.0) }
}

fn check(polygon: &[Point]) -> Result<f64, RegionError> {
    if polygon.len() < 3 {
        return Err(RegionError::TooFewPoints);
    }
    if polygon
        .iter()
        .any(|point| !point.0.is_finite() || !point.1.is_finite())
    {
        return Err(RegionError::NotFinite);
    }
    if polygon
        .iter()
        .any(|point| point.0.abs() > MAX_COORD || point.1.abs() > MAX_COORD)
    {
        return Err(RegionError::OutOfRange);
    }
    let base = polygon[0];
    let area2: f64 = polygon
        .iter()
        .zip(polygon.iter().cycle().skip(1))
        .map(|(a, b)| (a.0 - base.0) * (b.1 - base.1) - (b.0 - base.0) * (a.1 - base.1))
        .sum();
    if area2.abs() < MIN_DOUBLE_AREA {
        return Err(RegionError::ZeroArea);
    }

    Ok(area2)
}

fn pixel_rect(polygon: &[Point]) -> Rect {
    let extent = |select: fn(&Point) -> f64| {
        let min = polygon.iter().map(select).fold(f64::INFINITY, f64::min);
        let max = polygon.iter().map(select).fold(f64::NEG_INFINITY, f64::max);
        (min.floor() as i64, max.ceil() as i64)
    };
    let (x0, x1) = extent(|point| point.0);
    let (y0, y1) = extent(|point| point.1);

    Rect { x0, x1, y0, y1 }
}

fn plan(polygon: &[Point], width: u32, height: u32) -> Result<Option<Plan>, RegionError> {
    let area2 = check(polygon)?;
    let canvas = Rect {
        x0: 0,
        x1: i64::from(width),
        y0: 0,
        y1: i64::from(height),
    };
    let Some(rect) = pixel_rect(polygon).intersect(canvas) else {
        return Ok(None);
    };
    if rect.pixels() > MAX_MASK_PIXELS {
        return Err(RegionError::TooLarge);
    }

    Ok(Some(Plan { area2, rect }))
}

#[cfg(test)]
mod tests {
    use super::{Bounds, RegionError, coverage_mask, is_hit};

    fn square() -> Vec<(f64, f64)> {
        vec![(2.0, 3.0), (12.0, 3.0), (12.0, 13.0), (2.0, 13.0)]
    }

    fn inside(polygon: &[(f64, f64)], px: f64, py: f64) -> bool {
        let mut hit = false;
        for (index, a) in polygon.iter().enumerate() {
            let b = polygon[(index + 1) % polygon.len()];
            if (a.1 > py) != (b.1 > py) && px < a.0 + (py - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                hit = !hit;
            }
        }
        hit
    }

    #[test]
    fn 四角の中は1で外は0になる() {
        let mask = coverage_mask(&square(), 20, 20).expect("作れる");

        assert_eq!(mask.get(2, 3), 1.0);
        assert_eq!(mask.get(11, 12), 1.0);
        assert_eq!(mask.get(1, 3), 0.0);
        assert_eq!(mask.get(12, 3), 0.0);
        assert_eq!(mask.get(5, 13), 0.0);
        assert_eq!(mask.get(5, 2), 0.0);
    }

    #[test]
    fn 辺が画素の真ん中を通るとき被覆率はちょうど半分で当たりになる() {
        let polygon = vec![(2.5, 0.0), (6.0, 0.0), (6.0, 4.0), (2.5, 4.0)];

        let mask = coverage_mask(&polygon, 8, 4).expect("作れる");

        assert_eq!(mask.get(2, 1), 0.5);
        assert!(is_hit(mask.get(2, 1)));
        assert_eq!(mask.get(3, 1), 1.0);
    }

    #[test]
    fn 被覆率が半分に少し足りなければ外れで少し多ければ当たる() {
        let just_under = vec![(2.51, 0.0), (6.0, 0.0), (6.0, 4.0), (2.51, 4.0)];
        let just_over = vec![(2.49, 0.0), (6.0, 0.0), (6.0, 4.0), (2.49, 4.0)];

        let under = coverage_mask(&just_under, 8, 4).expect("作れる");
        let over = coverage_mask(&just_over, 8, 4).expect("作れる");

        assert!((under.get(2, 1) - 0.49).abs() < 1e-12);
        assert!(!is_hit(under.get(2, 1)));
        assert!((over.get(2, 1) - 0.51).abs() < 1e-12);
        assert!(is_hit(over.get(2, 1)));
    }

    #[test]
    fn 斜めの辺は重なった面積どおりの被覆率になる() {
        let polygon = vec![(0.0, 0.0), (4.0, 0.0), (0.0, 4.0)];

        let mask = coverage_mask(&polygon, 4, 4).expect("作れる");

        assert!((mask.get(0, 0) - 1.0).abs() < 1e-12);
        assert!((mask.get(3, 0) - 0.5).abs() < 1e-12);
        assert!((mask.get(2, 1) - 0.5).abs() < 1e-12);
        assert_eq!(mask.get(3, 3), 0.0);
        let total: f64 = (0..4)
            .flat_map(|y| (0..4).map(move |x| (x, y)))
            .map(|(x, y)| mask.get(x, y))
            .sum();
        assert!((total - 8.0).abs() < 1e-9);
    }

    #[test]
    fn 頂点が時計回りでも反時計回りでも同じマスクになる() {
        let clockwise = vec![(1.2, 1.7), (7.3, 2.1), (5.9, 6.4), (2.2, 5.5)];
        let mut counter = clockwise.clone();
        counter.reverse();

        let a = coverage_mask(&clockwise, 12, 10).expect("作れる");
        let b = coverage_mask(&counter, 12, 10).expect("作れる");

        assert_eq!(a.bounds(), b.bounds());
        for y in 0..10 {
            for x in 0..12 {
                assert!((a.get(x, y) - b.get(x, y)).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn 頂点の始まりをずらしても同じマスクになる() {
        let polygon = vec![(1.2, 1.7), (7.3, 2.1), (5.9, 6.4), (2.2, 5.5)];
        let mut shifted = polygon.clone();
        shifted.rotate_left(2);

        let a = coverage_mask(&polygon, 12, 10).expect("作れる");
        let b = coverage_mask(&shifted, 12, 10).expect("作れる");

        for y in 0..10 {
            for x in 0..12 {
                assert!((a.get(x, y) - b.get(x, y)).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn 値を持つ範囲は多角形を囲む画素の範囲を画像の中に切ったものになる() {
        let polygon = vec![(-5.0, 3.0), (11.4, 3.0), (11.4, 13.0), (-5.0, 13.0)];

        let mask = coverage_mask(&polygon, 10, 20).expect("作れる");

        assert_eq!(
            mask.bounds(),
            Some(Bounds {
                height: 10,
                width: 10,
                x: 0,
                y: 3
            })
        );
        assert_eq!(mask.get(0, 3), 1.0);
        assert_eq!(mask.get(9, 12), 1.0);
        assert_eq!(mask.get(0, 2), 0.0);
        assert_eq!(mask.get(0, 13), 0.0);
    }

    #[test]
    fn 凹みのある多角形の凹みの中は厳密に0になる() {
        let polygon = vec![
            (0.0, 0.0),
            (4.0, 0.0),
            (4.0, 6.0),
            (8.0, 6.0),
            (8.0, 0.0),
            (12.0, 0.0),
            (12.0, 10.0),
            (0.0, 10.0),
        ];

        let mask = coverage_mask(&polygon, 12, 10).expect("作れる");

        for y in 0..6 {
            for x in 4..8 {
                assert_eq!(mask.get(x, y), 0.0, "({x}, {y})");
            }
        }
        assert_eq!(mask.get(2, 3), 1.0);
        assert_eq!(mask.get(6, 8), 1.0);
    }

    #[test]
    fn 画像の完全に外にある多角形は範囲なしで全部0になる() {
        let polygon = vec![(30.0, 30.0), (40.0, 30.0), (40.0, 40.0)];

        let mask = coverage_mask(&polygon, 20, 20).expect("作れる");

        assert_eq!(mask.bounds(), None);
        assert_eq!(mask.get(0, 0), 0.0);
    }

    #[test]
    fn 不正な多角形は誤りになる() {
        let line = vec![(0.0, 0.0), (1.0, 1.0), (2.0, 2.0)];
        let bowtie = vec![(0.0, 0.0), (2.0, 2.0), (2.0, 0.0), (0.0, 2.0)];
        let cases = [
            (vec![(0.0, 0.0), (1.0, 1.0)], RegionError::TooFewPoints),
            (vec![], RegionError::TooFewPoints),
            (
                vec![(0.0, 0.0), (1.0, f64::NAN), (2.0, 0.0)],
                RegionError::NotFinite,
            ),
            (
                vec![(0.0, 0.0), (f64::INFINITY, 1.0), (2.0, 0.0)],
                RegionError::NotFinite,
            ),
            (
                vec![(0.0, 0.0), (2e9, 1.0), (2.0, 0.0)],
                RegionError::OutOfRange,
            ),
            (line, RegionError::ZeroArea),
            (bowtie, RegionError::ZeroArea),
            (
                vec![(1.0, 1.0), (1.0, 1.0), (1.0, 1.0)],
                RegionError::ZeroArea,
            ),
        ];

        for (polygon, expected) in cases {
            assert_eq!(
                coverage_mask(&polygon, 10, 10),
                Err(expected),
                "{polygon:?}"
            );
        }
    }

    #[test]
    fn 範囲が大きすぎるときは誤りになる() {
        let polygon = vec![(0.0, 0.0), (100_000.0, 0.0), (100_000.0, 100_000.0)];

        let result = coverage_mask(&polygon, 100_000, 100_000);

        assert_eq!(result, Err(RegionError::TooLarge));
    }

    #[test]
    fn 被覆率は画素を細かく分けて数えた割合と合う() {
        let polygon = vec![
            (-3.2, 1.4),
            (6.7, 0.3),
            (8.9, 5.1),
            (5.2, 4.4),
            (4.8, 9.6),
            (10.5, 13.7),
            (-1.1, 10.2),
        ];

        let mask = coverage_mask(&polygon, 12, 12).expect("作れる");

        for y in 0..12_u32 {
            for x in 0..12_u32 {
                let count = (0..64)
                    .flat_map(|j| (0..64).map(move |i| (i, j)))
                    .filter(|(i, j)| {
                        let px = f64::from(x) + (f64::from(*i) + 0.5) / 64.0;
                        let py = f64::from(y) + (f64::from(*j) + 0.5) / 64.0;
                        inside(&polygon, px, py)
                    })
                    .count();
                let expected = count as f64 / 4096.0;
                assert!((mask.get(x, y) - expected).abs() < 0.01, "({x}, {y})");
                if count == 0 {
                    assert_eq!(mask.get(x, y), 0.0, "({x}, {y})");
                }
                if count == 4096 {
                    assert_eq!(mask.get(x, y), 1.0, "({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn 同じ入力からはいつも同じマスクができる() {
        let polygon = vec![(1.3, 1.1), (9.7, 2.2), (8.1, 8.8), (2.4, 7.5)];

        let a = coverage_mask(&polygon, 12, 12).expect("作れる");
        let b = coverage_mask(&polygon, 12, 12).expect("作れる");

        assert_eq!(a, b);
    }
}
