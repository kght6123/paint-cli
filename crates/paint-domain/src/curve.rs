// 曲線の計算（DESIGN §4・§5「曲線」）。点を全部通る centripetal Catmull-Rom を、3 次ベジェに直し、直線に割った折れ線にする。
// stroke・smudge・region add --smooth で同じ関数を使う。曲線と折れ線のずれは 0.05px 以下。
// ここは計算だけ。平方根は libm（環境によらず同じ結果）。

// crate::region::{A, B} は、このクレートの region.rs から A と B を取り込む（use・crate::・{ } は説明済み）。MAX_COORD は座標の上限、Point は (f64, f64) の別名。
use crate::region::{MAX_COORD, Point};
// from_fn は、番号から値を作って配列にする関数（color.rs の linear_table で説明済み）。名前だけ取り込むので、from_fn(...) と短く呼べる。
use std::array::from_fn;
// once(値) は、値を 1 つだけ出す並び（イテレータ）を作る。chain で、ほかの並びの前や後ろにつなぐのに使う。
use std::iter::once;

// 点の数の上限。
// usize は、並びの長さや番号に使う整数の型。pub const は region.rs で説明済み。
pub const MAX_POINTS: usize = 1000;

// 1 本の曲線（閉じた輪も 1 本）を割った直線の数の合計の上限。
// pub const と usize は MAX_POINTS と同じ。65_536 の _ は、桁を読みやすくする区切り（color.rs で説明済み）で、値は 65536。
pub const MAX_SEGMENTS: usize = 65_536;

// 曲線と折れ線のずれの上限（px）。直線の数 n の式に使う。
// pub の無い const は、このファイルの中だけで使う（説明済み）。
const TOLERANCE: f64 = 0.05;

// 曲線にできなかった理由。どれも、頼み方が悪い（入力の誤り）ことを表す。
// derive は error.rs で説明済み。Debug は {:?} での表示、Eq と PartialEq は == での比べ方。
#[derive(Debug, Eq, PartialEq)]
// enum は「いくつかの形のうちどれか」。どの形も値を持たず、理由の名前だけ。形は名前の順に並べる（clippy の決まり）。
pub enum CurveError {
    DuplicatePoint,
    NotFinite,
    OutOfRange,
    TooFewPoints,
    TooManyPoints,
    TooManySegments,
}

/// 点を全部通る、閉じない曲線を、折れ線にして返す。点が 1 つなら 1 点、2 つなら直線（2 点）。両端の向こうには、隣の点を折り返した点（2×端 − 隣）を置いて計算する。
/// # Errors
/// 点が無い・1,000 個を超える・有限でない・座標が大きすぎる・続けて同じ点があるとき、割った直線の合計が 65,536 本を超えるとき。
// &[Point] は、Point の並びを借りる形（スライス。読むだけ）。Result<Vec<Point>, CurveError> は、成功なら点の Vec、失敗なら CurveError。
pub fn curve_points(points: &[Point]) -> Result<Vec<Point>, CurveError> {
    // 同じ名前 points の変数を作ると、前の points は隠れて使えなくなる（シャドーイング）。checked が誤りを返したら、? でここで関数を抜ける。
    let points = checked(points, 1)?;
    // len() は並びの長さ。1 点か 2 点なら曲線にせず、そのまま返す。
    if points.len() < 3 {
        // Ok(...) は成功の値。to_vec は、借りた並びの複製の Vec（説明済み）。
        return Ok(points.to_vec());
    }
    // 最後の点の番号（番号は 0 から数える）。
    let last = points.len() - 1;
    // once(a).chain(b).chain(c) は、a、b の全部、c の順につないだ 1 本の並び。points.iter().copied() は、借りた点を値のコピーにして取り出す（Point は Copy）。points[0] のように [番号] で 1 つ取り出す。collect で Vec にまとめる（型は左の : Vec<Point> から決まる）。
    let all: Vec<Point> = once(reflect(points[0], points[1]))
        .chain(points.iter().copied())
        .chain(once(reflect(points[last], points[last - 1])))
        .collect();

    // flatten の 1 つ目の引数は、区間の番号 i（0..last）ごとの 4 点の配列の並び。from_fn(|k| all[i + k]) は、k = 0, 1, 2, 3 の値 all[i + k] を並べた、長さ 4 の配列を作る（長さは flatten の引数の型 [Point; 4] から決まる）。クロージャは外の変数 all と i を使える。
    // flatten は Result を返すので、Ok(...) で包み直さず、そのまま最後の式（; なし）として返す。flatten が Err なら、その Err がそのまま呼び出し元へ渡る。
    flatten((0..last).map(|i| from_fn(|k| all[i + k])), points[0])
}

/// 点を順に全部通る、閉じた曲線（輪）を、折れ線にして返す。最後の点から最初の点への区間も曲線にする。返す点の列は、最初の点を最後に繰り返さない（多角形として閉じる）。
/// # Errors
/// 点が 3 個未満・1,000 個を超える・有限でない・座標が大きすぎる・続けて同じ点（最後と最初も）があるとき、割った直線の合計が 65,536 本を超えるとき。
pub fn closed_curve_points(points: &[Point]) -> Result<Vec<Point>, CurveError> {
    // checked で確かめる（3 点未満なら誤り）。同じ名前で隠す（説明済み）。
    let points = checked(points, 3)?;
    let n = points.len();
    // == は、2 つの値が等しいか。最初と最後の点が同じだと、輪の最後の区間の長さが 0 になるので断る。
    if points[0] == points[n - 1] {
        // Err(...) は失敗の値。return で、ここで関数を終える。
        return Err(CurveError::DuplicatePoint);
    }
    // (0..n) は 0 から n - 1 の範囲。map は、取り出されたときに計算する並びを作る（ここではまだ計算しない）。% n は余りで、番号が端をはみ出したら反対の端に回る（輪）。k = 0 が 1 つ前の点。n を足すのは、i = 0, k = 0 のときの 0 - 1 が usize で負になるのを避けるため。
    let quads = (0..n).map(|i| from_fn(|k| points[(i + n + k - 1) % n]));
    // mut は、あとで書き換える変数。quads は並びなので、flatten の impl Iterator の引数にそのまま渡せる。
    // flatten は直線の数が多すぎると Err を返す。? で、ここで関数を抜ける。
    let mut ring = flatten(quads, points[0])?;
    // pop は、Vec の最後の 1 つを取り除く。最後の点は最初の点と同じなので捨てる（多角形として閉じる）。返ってくる Option は使わず、捨てる。
    ring.pop();

    Ok(ring)
}

// 点の列を確かめる。min は、必要な点の数の下限。
// 戻り値の &[Point] は、渡された並びを借りたまま返す（複製しない）。
fn checked(points: &[Point], min: usize) -> Result<&[Point], CurveError> {
    if points.len() < min {
        return Err(CurveError::TooFewPoints);
    }
    if points.len() > MAX_POINTS {
        return Err(CurveError::TooManyPoints);
    }
    // any(|p| 条件) は、1 つでも条件が true なら true。! は反転、|| は「または」。is_finite() は、NaN と無限大のどちらでもない数なら true。p.0 と p.1 は、点の x と y。
    if points.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
        return Err(CurveError::NotFinite);
    }
    // abs() は絶対値、max は大きい方。x と y のどちらかの絶対値が上限を超えたら誤り。
    if points.iter().any(|p| p.0.abs().max(p.1.abs()) > MAX_COORD) {
        return Err(CurveError::OutOfRange);
    }
    // windows(2) は、隣り合う 2 つずつ（説明済み）。続けて同じ点があれば誤り。
    if points.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(CurveError::DuplicatePoint);
    }

    Ok(points)
}

// 端の点 end の向こうに置く点（2×端 − 隣）。
// 引数 end と next は、どちらも点（タプル）。下の式は、( , ) のタプルを最後の式として返す（x と y の組）。
fn reflect(end: Point, next: Point) -> Point {
    (2.0 * end.0 - next.0, 2.0 * end.1 - next.1)
}

// 区間ごと（前後の点つき）の 4 点を、折れ線の点にして、first のあとにつなぐ。点を作る前に、全区間の直線の数を足して、上限を超えていれば断る。
// impl Iterator<Item = [Point; 4]> は、「[Point; 4]（点 4 つの配列）を 1 つずつ出す並び」なら何でも受け取れる引数の型（Vec の iter でも、map の結果でもよい）。
// 引数が長いときは、1 行に 1 つずつ書いて、最後の , のあとに ) を置く（rustfmt の形）。
// 戻り値の Result<Vec<Point>, CurveError> は、成功なら点の Vec、失敗なら CurveError（curve_points と同じ）。
fn flatten(
    quads: impl Iterator<Item = [Point; 4]>,
    first: Point,
) -> Result<Vec<Point>, CurveError> {
    // 区間ごとに、3 次ベジェと、割る直線の数 n の組を作る。n は f64 のまま持つ（巨大な値も、あふれずに比べられる）。
    // Vec<(A, B)> は、組（タプル）の Vec。ここは（4 点の配列, 直線の数 f64）の組の並び。型を左に書いて、最後の collect の行き先にする。
    let curves: Vec<([Point; 4], f64)> = quads
        // quads.map(bezier) は、関数の名前をそのまま渡す書き方（説明済み）。区間ごとの 4 点を、3 次ベジェの 4 点にする。
        .map(bezier)
        // クロージャが ( , ) の組を返す。beziers は配列（Copy）なので、組に入れたあとも line_count に渡せる（2 回使える）。
        .map(|beziers| (beziers, line_count(beziers)))
        .collect();
    // 組の中の n だけを足す。|(_, n)| は、組を分けて受け取り、_ は使わない印。
    // curves.iter() は借りて回す（curves はあとでも使う）。n は借りた f64（&f64）で、sum は &f64 も足せる。型は左の : f64 で決まる（stroke.rs で説明済み）。
    let total: f64 = curves.iter().map(|(_, n)| n).sum();
    // MAX_SEGMENTS は usize、total は f64 で、型が違うと比べられない。as f64 で、MAX_SEGMENTS を小数にしてから > で比べる（as は stroke.rs で説明済み）。
    if total > MAX_SEGMENTS as f64 {
        // Err(..) を return して、ここで関数を終える（説明済み）。点はまだ作っていない。
        return Err(CurveError::TooManySegments);
    }

    // flat_map(...) は、区間ごとに segment が返す点の Vec を、1 本につなぐ。ここまで来れば、n は 65,536 以下なので、as usize で切れない。先頭に first を足して、collect で Vec にする。
    // curves.into_iter() は、curves の持ち主を移して、組を 1 つずつ取り出す（これ以後 curves は使えない。iter() は借りるだけ）。
    // |(beziers, n)| は、組を 2 つの変数に分けて受け取るクロージャ。n は f64 なので、as usize で整数にしてから segment に渡す。
    // 外側の Ok(...) は、collect した Vec を、成功の値で包む。
    Ok(once(first)
        .chain(
            curves
                .into_iter()
                .flat_map(|(beziers, n)| segment(beziers, n as usize)),
        )
        .collect())
}

// 3 次ベジェ（4 点）を割る直線の数 n。f64 のまま返す（点の座標が大きいと、usize にあふれるほど大きくなるため）。
// [Point; 4] は、Point を 4 つ並べた配列（color.rs で説明済み。長さ 4 が型に入っている）。
// 引数の場所で、配列を 4 つの変数に分けて受け取る（pick.rs と bezier で説明済み）。-> f64 は戻り値の型。
fn line_count([b0, b1, b2, b3]: [Point; 4]) -> f64 {
    // 3 つの点の曲がり具合 |a − 2m + c|。
    // |a, m, c| 式 は、3 つの点を受け取って値を返すクロージャ。変数 bend に入れて 2 回使う。引数の型は : で書く。libm::hypot(x, y) は √(x² + y²)。
    let bend =
        |a: Point, m: Point, c: Point| libm::hypot(a.0 - 2.0 * m.0 + c.0, a.1 - 2.0 * m.1 + c.1);
    // クロージャも、関数と同じ bend(...) で呼ぶ。f64 の max は、大きい方の値。
    let d = bend(b0, b1, b2).max(bend(b1, b2, b3));

    // sqrt は平方根、ceil は切り上げ。f64 の max(1.0) で、少なくとも 1 本にする（NaN は 1 になる）。
    // 最後の式（; なし）が戻り値。ceil の結果は f64 のままで、as usize で整数に直さない（巨大な値が usize にあふれないように）。
    libm::ceil(libm::sqrt(0.75 * d / TOLERANCE)).max(1.0)
}

// 3 次ベジェ（4 点）の、始まりの b0 から終わりの b3 までを、n 個の直線に割る。始まりの b0 は含めず、終わりの b3 は含める。
// n: usize は、割る直線の数（整数）。引数の分け方は line_count と同じ。呼ぶ側（flatten）が、f64 の n を as usize で直して渡す。
fn segment([b0, b1, b2, b3]: [Point; 4], n: usize) -> Vec<Point> {
    // 1..=n は、1 から n まで（n も含む）。k = 0 の始まりの点は含めない。map の k as f64 / n as f64 は、整数を小数に直してから割った割合 k / n。at が、その割合の点を返す。
    (1..=n)
        .map(|k| at([b0, b1, b2, b3], k as f64 / n as f64))
        .collect()
}

// centripetal（間隔は距離の平方根）の Catmull-Rom の p1 から p2 までを、同じ曲線の 3 次ベジェの制御点にする。
// 引数の場所でも、配列を 4 つの変数に分けて受け取れる（let [..] = と同じ分け方）。
fn bezier([p0, p1, p2, p3]: [Point; 4]) -> [Point; 4] {
    // 4 つの値を [ , , , ] に並べて、長さ 4 の配列を返す。始点 p1、終点 p2、その間の 2 つの制御点。
    [p1, handle(p0, p1, p2), handle(p3, p2, p1), p2]
}

// 点 mid から、next へ向かうベジェの制御点。prev は mid の反対側の隣。
// 間隔 d は距離の平方根なので d² は距離そのもの。制御点 = mid + (d_in²·(next − mid) + d_out²·(mid − prev)) / (3·d_in·(d_in + d_out))。
fn handle(prev: Point, mid: Point, next: Point) -> Point {
    let l_in = libm::hypot(mid.0 - prev.0, mid.1 - prev.1);
    let l_out = libm::hypot(next.0 - mid.0, next.1 - mid.1);
    // 2 つの値を組にして、2 つの変数に同時に入れる（region.rs の if の分け方と同じ）。
    let (d_in, d_out) = (libm::sqrt(l_in), libm::sqrt(l_out));
    let scale = 3.0 * d_in * (d_in + d_out);
    // 折り返した点が端の点と同じになると l_in が 0 で scale も 0 になり、0 ÷ 0 の NaN が出る。向きが決まらないので、制御点は mid のまま（直線のように進む）。
    if scale == 0.0 {
        return mid;
    }

    // ( , ) のタプルを、最後の式として返す（x と y の組）。
    (
        mid.0 + (l_in * (next.0 - mid.0) + l_out * (mid.0 - prev.0)) / scale,
        mid.1 + (l_in * (next.1 - mid.1) + l_out * (mid.1 - prev.1)) / scale,
    )
}

// 3 次ベジェの、割合 t（0〜1）の点。
// 引数の配列を 4 つに分ける（bezier と同じ）。
fn at([b0, b1, b2, b3]: [Point; 4], t: f64) -> Point {
    let u = 1.0 - t;
    // 4 つの値の配列 w。w[0] は、番号 0 の値。
    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];

    (
        w[0] * b0.0 + w[1] * b1.0 + w[2] * b2.0 + w[3] * b3.0,
        w[0] * b0.1 + w[1] * b1.1 + w[2] * b2.1 + w[3] * b3.1,
    )
}

// cfg(test) は、cargo test のときだけ作る印（説明済み）。
#[cfg(test)]
mod tests {
    // use super::{...} は、1 つ上（このファイルの本体）の名前をまとめて使う（region.rs で説明済み）。
    use super::{CurveError, MAX_POINTS, MAX_SEGMENTS, closed_curve_points, curve_points, handle};
    // { } の中の 2 つの名前をまとめて取り込む（説明済み）。MAX_COORD は座標の上限で、上限の点を作るのに使う。Point は点（x, y）の別名。
    use crate::region::{MAX_COORD, Point};

    // 基準の曲線。Barry-Goldman の式（centripetal の Catmull-Rom を、線形補間だけで求める別の計算）で、4 点の真ん中の区間の割合 s（0〜1）の点を返す。
    fn reference(quad: [Point; 4], s: f64) -> Point {
        // bend と同じ、クロージャの形。
        let knot = |a: Point, b: Point| libm::sqrt(libm::hypot(b.0 - a.0, b.1 - a.1));
        let t1 = knot(quad[0], quad[1]);
        let t2 = t1 + knot(quad[1], quad[2]);
        let t3 = t2 + knot(quad[2], quad[3]);
        let t0 = 0.0;
        let t = t1 + s * (t2 - t1);
        // { } のブロックで書いたクロージャ。中の let w は、クロージャの中だけの変数。外の変数 t を、そのまま使える。最後の式（タプル）が戻り値。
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
        // 組を 2 つの変数に分ける（説明済み）。
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        // clamp(0.0, 1.0) は、値を 0.0 以上 1.0 以下に収める（外れたら端の値にする）。
        let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);

        libm::hypot(p.0 - (a.0 + t * dx), p.1 - (a.1 + t * dy))
    }

    // 基準の曲線の点から、折れ線までの距離の最大。quads は、区間ごとの 4 点。
    // &[[Point; 4]] は、「4 点の配列」の並びを借りる形。
    fn max_gap(polyline: &[Point], quads: &[[Point; 4]]) -> f64 {
        // : f64 で型を決める。mut で、あとから大きい値に書き換える。
        let mut gap: f64 = 0.0;
        // for ... in は、並びの要素を 1 つずつ取り出して繰り返す。quads は借りた並びなので、quad も借りた値（&[Point; 4]）。
        for quad in quads {
            // 0..=500 は、0 から 500 まで（500 も含む）。
            for k in 0..=500 {
                // *quad は、借りた配列の中身を取り出す（配列は Copy なのでコピーされる）。f64::from(k) は、整数 k を f64 にする（as と違い、値が失われない型どうしだけ使える）。
                let p = reference(*quad, f64::from(k) / 500.0);
                // polyline.windows(2) は、折れ線の隣り合う 2 点（1 本の直線）ごと。map で点 p からの距離を求め、fold(f64::INFINITY, f64::min) で最小を取る（region.rs で説明済み）。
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
        // vec![...] は、要素を並べた Vec を作るマクロ。ここは、先頭に折り返した点 1 つだけの Vec。
        let mut all = vec![(
            2.0 * points[0].0 - points[1].0,
            2.0 * points[0].1 - points[1].1,
        )];
        // extend_from_slice は、並びの中身を後ろにまとめて足す（説明済み）。
        all.extend_from_slice(points);
        // push は、Vec の最後に 1 つ足す。( ( ... ) ) の外側は push の括弧、内側は点のタプル。
        all.push((
            2.0 * points[n - 1].0 - points[n - 2].0,
            2.0 * points[n - 1].1 - points[n - 2].1,
        ));
        // windows(4) は、隣り合う 4 つずつ。それぞれを配列 [Point; 4] にして、collect で Vec にまとめる（型は戻り値から決まる）。
        all.windows(4).map(|w| [w[0], w[1], w[2], w[3]]).collect()
    }

    // 閉じた輪の区間ごとの 4 点。
    fn closed_quads(points: &[Point]) -> Vec<[Point; 4]> {
        let n = points.len();
        // 各区間（点 i から i + 1）の、前後の点つきの 4 点。(i + n - 1) % n は、番号が負にならず、端から端へ回る。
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
    // Vec<Vec<Point>> は、「点の並び」の並び（入れ子）。外側の vec![ ] の中に、vec![ ] を並べる。(x, y) が 1 つの点。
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

    // #[test] は、cargo test が動かす関数の印。名前は日本語で書く（golden.rs で説明済み）。
    #[test]
    fn 点が1つなら1点だけを返す() {
        // assert_eq!(左, 右) は、等しくなければテストを落とす。&[(3.0, 4.0)] は、1 点だけの配列を借りる。右は Ok(...) の成功の値（CurveError が PartialEq なので、Result ごと比べられる）。
        assert_eq!(curve_points(&[(3.0, 4.0)]), Ok(vec![(3.0, 4.0)]));
    }

    #[test]
    fn 点が2つならただの直線になる() {
        let line = curve_points(&[(0.0, 0.0), (10.0, 5.0)]);

        assert_eq!(line, Ok(vec![(0.0, 0.0), (10.0, 5.0)]));
    }

    #[test]
    fn 点が無いと誤りになる() {
        // &[] は、空の並びを借りる。
        assert_eq!(curve_points(&[]), Err(CurveError::TooFewPoints));
    }

    #[test]
    fn 点は1000個まで使え1001個は誤りになる() {
        // 戻り値の型を書いたクロージャ（|引数| -> 型 { ... }）。count 個の点を作る。i as f64 は整数を小数に、i % 7 は 7 で割った余り。
        let many = |count: usize| -> Vec<Point> {
            (0..count).map(|i| (i as f64, (i % 7) as f64)).collect()
        };

        // assert!(条件) は、false ならテストを落とす。is_ok() は、Ok のとき true。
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

        // [a, a] は、同じ点が続く配列。Point は Copy なので、a を何度書いても使える。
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
        // 下の f64::NAN は「数でない値」、f64::INFINITY は無限大。どちらも有限ではない。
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
        // 1.0e9 は 10 の 9 乗（region.rs の 1e9 と同じ書き方）。上限ちょうどの座標は通る。
        assert_eq!(curve_points(&[(-1.0e9, 1.0e9)]), Ok(vec![(-1.0e9, 1.0e9)]));
    }

    #[test]
    fn 閉じない曲線は書いた点を順に全部通る() {
        // samples() が返す Vec を、点の並びごとに 1 つずつ取り出す。
        for points in samples() {
            // &points は、Vec<Point> を借りて &[Point] として渡す。expect は、失敗ならメッセージつきでテストを落とす（説明済み）。
            let line = curve_points(&points).expect("曲線にできる");
            // 次に探し始める番号。書いた点が、折れ線に順に出てくることを確かめる。
            let mut from = 0;

            // &points は、借りて回す（points をあとでも使える）。
            for point in &points {
                // line[from..] は、番号 from から最後までの一部分。position(|p| 条件) は、条件に合う最初の要素の番号を Option<usize> で返す（無ければ None）。
                let found = line[from..].iter().position(|p| p == point);
                // assert! の 2 つ目の引数は、落ちたときのメッセージ。{point:?} は、変数 point を Debug の形で埋める。is_some() は、Some のとき true。
                assert!(found.is_some(), "{point:?} を通らない");
                // += は、足して入れ直す。unwrap_or(0) は、Some なら中の値、None なら 0。
                from += found.unwrap_or(0);
            }
            // first() と last() は、先頭と最後の要素（Option）。Option どうしを == で比べる。
            assert_eq!(line.first(), points.first());
            assert_eq!(line.last(), points.last());
        }
    }

    #[test]
    fn 閉じた輪は書いた点を順に全部通り最初の点を繰り返さない() {
        for points in samples() {
            // 閉じた輪も、同じ形で確かめる。
            let ring = closed_curve_points(&points).expect("輪にできる");
            let mut from = 0;

            for point in &points {
                let found = ring[from..].iter().position(|p| p == point);
                assert!(found.is_some(), "{point:?} を通らない");
                from += found.unwrap_or(0);
            }
            assert_eq!(ring.first(), points.first());
            // assert_ne! は、等しくないことを確かめる。輪は、最初の点を最後に繰り返さない。
            assert_ne!(ring.last(), points.first());
        }
    }

    #[test]
    fn 閉じない曲線と基準の曲線のずれは005px以下() {
        for points in samples() {
            let line = curve_points(&points).expect("曲線にできる");

            let gap = max_gap(&line, &open_quads(&points));

            // メッセージの {gap} は、変数 gap をそのまま埋める。
            assert!(gap <= 0.05, "ずれ {gap}");
        }
    }

    #[test]
    fn 閉じた輪と基準の曲線のずれは005px以下() {
        for points in samples() {
            let mut ring = closed_curve_points(&points).expect("輪にできる");
            // 最後の区間（最後の点から最初の点）も比べるため、最初の点を足して折れ線として閉じる。
            // push は、Vec の最後に 1 つ足す（説明済み）。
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
        // all(|p| 条件) は、全部が条件を満たすとき true。(0.0..=40.0).contains(&x) は、範囲に x が入るか（説明済み）。
        assert!(line.iter().all(|p| (0.0..=40.0).contains(&p.0)));
    }

    #[test]
    fn 等間隔に並んだ3点の端は折り返した点で計算され直線になる() {
        let line = curve_points(&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)]).expect("曲線にできる");

        assert!(line.iter().all(|p| p.1 == 0.0));
        assert_eq!(line.len(), 3);
    }

    // 3 点（左端、真ん中、右端）の曲線。右端の x だけを動かして、割った直線の数を 1 本ずつ変える。
    // -> [Point; 3] は、点 3 つの配列を返す型（color.rs で説明済み）。10_000_000.0 の _ は桁の区切り。本体の [ ... ] の最後の式（; なし）が、そのまま戻り値の配列。
    fn three_points(right: f64) -> [Point; 3] {
        [(0.0, 0.0), (10_000_000.0, 10_000_000.0), (right, 0.0)]
    }

    #[test]
    fn 割った直線がちょうど_65536_本なら通り_65537_本なら断る() {
        // 右端の x が 420,467,696 のとき割った直線は 65,536 本、1 大きい 420,467,697 のとき 65,537 本。
        // &three_points(..) は、返ってきた配列を借りて渡す（curve_points の引数は &[Point]。配列は借りると並びとして渡せる）。expect("...") は、Ok なら中身、Err なら説明を出してテストを止める（説明済み）。
        let ok = curve_points(&three_points(420_467_696.0)).expect("65,536 本は通る");
        // expect を付けないので、over は Result のまま（Err の値を、次の assert_eq! で比べる）。
        let over = curve_points(&three_points(420_467_697.0));

        // 点は、始まりの 1 点と、直線ごとの終わりの点。
        // assert_eq!(左, 右) は、等しくなければテストを止める（説明済み）。len() は usize なので、usize の MAX_SEGMENTS とそのまま比べられる。
        assert_eq!(ok.len() - 1, MAX_SEGMENTS);
        // Result どうしも assert_eq! で比べられる（CurveError に PartialEq と Debug があるため）。Err(..) は、失敗の値を書く形。
        assert_eq!(over, Err(CurveError::TooManySegments));
    }

    #[test]
    fn 座標が上限の点を千個行き来させても点を作る前に断る() {
        // x は上限の正負を交互に、y は 0 から増やす（続けて同じ点にならない）。
        // (0..MAX_POINTS) は、0 から MAX_POINTS - 1 までの範囲（usize）。map で番号 index ごとに点を作り、collect で Vec にまとめる（型は左の : Vec<Point> から決まる）。
        // |index| { ... } は、{ } で書いたクロージャ。最後の式（x, y の組）が戻り値。
        let points: Vec<Point> = (0..MAX_POINTS)
            .map(|index| {
                // let x = if 条件 { 値 } else { 値 }; は、if が値になる形（stroke.rs で説明済み）。index % 2 == 0 は、偶数のとき。-MAX_COORD は、負の数にする（前に - を付ける）。
                let x = if index % 2 == 0 {
                    MAX_COORD
                } else {
                    -MAX_COORD
                };
                // usize から f64 へは f64::from で直接は直せないので、u32::try_from(index) で u32 にしてから f64::from で小数にする（try_from と expect は test_jpeg.rs で説明済み。0〜999 なので必ず収まる）。
                // ( , ) は x と y の組で、クロージャの最後の式なので、そのまま点になる。
                (x, f64::from(u32::try_from(index).expect("収まる")))
            })
            .collect();

        // &points は、Vec<Point> を借りて渡す（引数は &[Point]）。Err(..) と比べる形は上と同じ。
        assert_eq!(curve_points(&points), Err(CurveError::TooManySegments));
        assert_eq!(
            closed_curve_points(&points),
            Err(CurveError::TooManySegments)
        );
    }

    #[test]
    fn 閉じた輪も割った直線の合計で数える() {
        // 4 点の正方形を、辺 2 億にする。輪の合計（4 区間の足し算）が 65,536 本を超える。
        // [ ( , ), ... ] は、点（組）を 4 つ並べた配列。_ は桁の区切り（上と同じ）。
        let square = [
            (0.0, 0.0),
            (200_000_000.0, 0.0),
            (200_000_000.0, 200_000_000.0),
            (0.0, 200_000_000.0),
        ];
        // 辺 1000 万なら、合計が 65,536 本に収まって通る。
        // square と同じ形の配列。
        let small = [
            (0.0, 0.0),
            (10_000_000.0, 0.0),
            (10_000_000.0, 10_000_000.0),
            (0.0, 10_000_000.0),
        ];

        assert_eq!(
            closed_curve_points(&square),
            Err(CurveError::TooManySegments)
        );
        // assert!(条件) は、条件が false ならテストを止める（説明済み）。&small は配列を借りて渡す。expect の結果の Vec の len() が、MAX_SEGMENTS 以下か。
        assert!(closed_curve_points(&small).expect("通る").len() <= MAX_SEGMENTS);
    }

    // v より 1 つ小さい f64。2×端 − 隣 が丸められて、端の点と同じになる点を作る。
    // to_bits() は、f64 を内部の 64 ビットの並び（u64）にする。正の f64 は、ビットの並びの大きさと数の大きさが同じ順なので、1 を引いてから f64::from_bits（ビットの並びから f64 を作る関数。型に付いた関数を :: で呼ぶ形）に戻すと、1 つ小さい f64 になる。v が 0.0 だと、引き算で 0 より下になり止まる（パニック）ので、v は正の数だけ。
    fn below(v: f64) -> f64 {
        f64::from_bits(v.to_bits() - 1)
    }

    #[test]
    fn 制御点が決まらない点は端の点のままで_nan_を出さない() {
        // 折り返した点が端と同じ（l_in が 0）、同じ点が 3 つ、の例。どれも scale が 0 になり、制御点は mid のまま。
        // (1.0, 0.0) は f64 の組（Point）。組は Copy なので、p を何度渡しても使える。assert_eq! は、2 つの値が等しいか（説明済み）で、組どうしも比べられる。
        let p = (1.0, 0.0);
        assert_eq!(handle(p, p, (5.0, 5.0)), p);
        assert_eq!(handle(p, p, p), p);
        assert_eq!(handle((5.0, 5.0), p, p), p);
    }

    #[test]
    fn 折り返した点が端と同じになる点列でも点は全部有限() {
        // 端の点の 1 つ下の点が隣にあると、折り返した点が端の点に丸められる。向きと軸を変えて並べる。
        // cases は、点の Vec の配列（vec! は説明済み）。点の数が違っても、Vec なので 1 つの配列に入る。
        let cases = [
            vec![(1.0, 0.0), (below(1.0), 0.0), (5.0, 5.0)],
            vec![(5.0, 5.0), (below(1.0), 0.0), (1.0, 0.0)],
            vec![(2.0, 3.0), (below(2.0), 3.0), (9.0, -4.0), (30.0, 8.0)],
            vec![(0.0, 4.0), (0.0, below(4.0)), (7.0, 1.0)],
        ];
        // for は、配列を持ち主ごと受け取り、Vec を 1 つずつ取り出す。points は、その Vec。
        for points in cases {
            let open = curve_points(&points).expect("通る");
            let closed = closed_curve_points(&points).expect("通る");
            // 開いた曲線も輪も、全部の点の x と y が有限。
            // a.into_iter().chain(b) は、a の要素の後に b の要素をつなぐ並び（記号の表の once(x).chain(y) と同じ形）。for の (x, y) は、点の組を分けて受け取る。is_finite() は、NaN と ±∞ でないとき true（説明済み）。&& は「かつ」。"{points:?}" は、失敗したときに出す文（説明済み）。
            for (x, y) in open.into_iter().chain(closed) {
                assert!(x.is_finite() && y.is_finite(), "{points:?}");
            }
        }
    }
}
