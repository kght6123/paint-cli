// paint stroke の線の被覆率（DESIGN §4・§5「1. paint stroke」）。折れ線と太さの列から、ぼかし付きの被覆率マスクを作る。
// 直線ごとに、画素の中心から芯までの距離 d と、そこでの半径 r から clamp(min(r, d + 0.5) − max(−r, d − 0.5), 0, 1) を求め、全部の直線での最大を取る（重なっても濃くならない）。
// ここは計算だけ。範囲・ぼかし・大きさの上限は region.rs の shape_mask に任せる。

// region.rs から 5 つの名前を取り込む。MAX_COORD は定数、Mask と RegionError は型、Point は別名、shape_mask は関数（pub(crate) なので、同じクレートの stroke.rs から使える）。
use crate::region::{MAX_COORD, Mask, Point, RegionError, shape_mask};
// once は curve.rs で説明済み。
use std::iter::once;

// 太さ（直径、px）の上限。
pub const MAX_WIDTH: f64 = 1000.0;

// 太さを書ける個数の上限。
// pub const と usize は curve.rs の MAX_POINTS と同じ。個数の上限なので、整数の型 usize にしている。
pub const MAX_WIDTH_COUNT: usize = 1000;

// 直線ごとに調べる四角の画素数の合計の上限（2^28）。
// 1 << 28 は、2 の 28 乗（region.rs の 1 << 25 と同じ書き方）。
const MAX_WORK_PIXELS: i64 = 1 << 28;

// 線のマスクを作れなかった理由。どれも、頼み方が悪い（入力の誤り）ことを表す。
// derive は curve.rs と同じ。
#[derive(Debug, Eq, PartialEq)]
// 値を持つ形のある enum。Region(RegionError) は、RegionError を 1 つ中に持つ形（error.rs で説明済み）。ほかは名前だけ。
pub enum StrokeError {
    InvalidPoints,
    InvalidWidth,
    Region(RegionError),
    TooHeavy,
    TooManyWidths,
}

// 太さが一定の 1 本の直線（太さの変わり目で切った 1 区間）。a から b まで、半径は ra から rb へ直線で変わる。
// Clone と Copy は、region.rs の Bounds で説明済み。f64 と Point だけなので Copy にできる。
#[derive(Clone, Copy)]
// pub の無い struct は、このファイルの中だけで使う。a と b は端の点、ra と rb は端の半径。
struct Piece {
    a: Point,
    b: Point,
    ra: f64,
    rb: f64,
}

// RegionError は ? でそのまま StrokeError にできる。
// impl From<A> for B は、A から B への変換を決める（error.rs で説明済み）。これがあると、? が RegionError を StrokeError に変える。
impl From<RegionError> for StrokeError {
    // Self は、impl の対象の型（ここでは StrokeError）。
    fn from(error: RegionError) -> Self {
        // Region の形に包んで返す。
        Self::Region(error)
    }
}

/// 折れ線 points と太さ widths から、線の被覆率マスクを、幅 width・高さ height の画像の上に作る。
/// 太さ（直径、px）は、折れ線の長さを等分した位置に順に当て、間は直線でつなぐ。変わり目には直線の切れ目を入れる。端は丸い。点が 1 つなら、丸い点（太さは 1 個だけ）。
/// 被覆率は、直線ごとの値の最大。feather はガウスの σ（px）で、範囲の外は厳密に 0。
/// # Errors
/// 点が無い・有限でない・座標が大きすぎるとき、太さが 1,000 個を超えるとき、太さが 0 以上 `MAX_WIDTH` 以下でない・全部 0・無いとき、点が 1 つで太さが 2 個以上のとき、feather が不正なとき、範囲が大きすぎるとき、調べる画素数の合計が 2^28 を超えるとき。
// points と widths は、借りた並び。width と height は画像の大きさ。成功ならマスク、失敗なら StrokeError。
pub fn stroke_mask(
    points: &[Point],
    widths: &[f64],
    feather: f64,
    width: u32,
    height: u32,
) -> Result<Mask, StrokeError> {
    // 不正なら、? で StrokeError をそのまま返す。
    let radii = radii_of(points, widths)?;
    // &radii は、Vec を借りて、スライスとして渡す。
    let pieces = split(points, &radii);
    // 全部の直線の四角を、fold で 1 つに合わせる。初めの値は「空の四角」（x0, y0 が i64 の最大、x1, y1 が最小。i64::MAX と i64::MIN は、i64 で表せる最大と最小）。|u, r| は、これまでの結果 u と、次の四角 r。合わせ方は merge で、min と max を関数として渡す。.map(piece_rect) は、関数の名前をそのまま渡す。
    let bbox = pieces
        .iter()
        .map(piece_rect)
        .fold([i64::MAX, i64::MAX, i64::MIN, i64::MIN], |u, r| {
            merge(u, r, i64::min, i64::max)
        });

    // shape_mask に、四角・ぼかし・画像の大きさ（組）と、クロージャを渡す。クロージャは、被覆率を数える範囲 window を受け取って paint を呼ぶ（外の変数 pieces を、そのまま使える）。shape_mask の結果が、この関数の戻り値。エラーの型 E は StrokeError になる（From<RegionError> を実装したため）。
    shape_mask(bbox, feather, (width, height), |window| {
        paint(&pieces, window)
    })
}

// 点と太さを確かめて、半径（太さの半分）の列にする。太さが 1 つだけなら、同じ半径を 2 つ並べる（始まりと終わり）。
fn radii_of(points: &[Point], widths: &[f64]) -> Result<Vec<f64>, StrokeError> {
    // NaN は範囲に入らないので、ここで断られる。
    // -MAX_COORD..=MAX_COORD は、-上限 から 上限 まで（含む）の範囲。contains(&v) で、v が入るか（説明済み）。
    let inside = |v: f64| (-MAX_COORD..=MAX_COORD).contains(&v);
    // is_empty() は、並びが空なら true。クロージャ inside も、inside(値) で呼ぶ。|| は左から調べて、true が出たらそこで止める。
    if points.is_empty() || points.iter().any(|p| !inside(p.0) || !inside(p.1)) {
        return Err(StrokeError::InvalidPoints);
    }
    // 太さの個数が上限を超えたら断る。
    // len() は並びの長さ（usize）。usize の MAX_WIDTH_COUNT と、そのまま > で比べられる（curve.rs の as f64 のような変換は要らない）。下の太さの中身の確認より前に、個数だけで断る。
    if widths.len() > MAX_WIDTH_COUNT {
        // Err(..) を return して、ここで関数を終える（説明済み）。
        return Err(StrokeError::TooManyWidths);
    }
    // 空と全部 0 は合計が 0。NaN は範囲に入らない。1 つの点に書ける太さは 1 個だけ。
    // && は「かつ」、|| は「または」。次の 3 つのどれかなら太さが不正。（1）点が 1 つで太さが 2 個以上、（2）!widths.iter().all(|w| ...) は、「全部が範囲に入っているわけではない」（w はすでに借りた値なので、contains(w) に & は付けない）、（3）sum::<f64>() は f64 を全部足す（::<型> は、足した結果の型を指定する書き方）。
    if (points.len() == 1 && widths.len() > 1)
        || !widths.iter().all(|w| (0.0..=MAX_WIDTH).contains(w))
        || widths.iter().sum::<f64>() == 0.0
    {
        return Err(StrokeError::InvalidWidth);
    }
    // w は借りた f64 だが、/ で f64 のように割れる。collect の先は、左の型 Vec<f64>。
    let mut radii: Vec<f64> = widths.iter().map(|w| w / 2.0).collect();
    // resize(新しい長さ, 足す値) は、Vec を指定の長さにする（足りない分は、2 つ目の値で埋める）。太さが 1 つなら、同じ半径を 2 つに増やす。usize の max(2) は、2 以上にする。
    radii.resize(radii.len().max(2), radii[0]);

    Ok(radii)
}

// 折れ線を、太さの変わり目（半径の列を、長さの等分に当てた位置）で切り、半径が直線で変わる区間に分ける。
// 長さが 0（点が 1 つ）なら、いちばん太い半径の、1 つの丸い点。
fn split(points: &[Point], radii: &[f64]) -> Vec<Piece> {
    // 各直線の長さ。windows(2) の pair は、隣り合う 2 点 [点, 次の点]。
    let lengths: Vec<f64> = points
        .windows(2)
        .map(|pair| libm::hypot(pair[1].0 - pair[0].0, pair[1].1 - pair[0].1))
        .collect();
    // sum は、全部を足す。型は左の : f64 で決まる。
    let total: f64 = lengths.iter().sum();
    if total == 0.0 {
        // copied は、借りた値のコピー。fold(0.0, f64::max) で、最大を取る（説明済み）。
        let r = radii.iter().copied().fold(0.0, f64::max);
        // Piece { 項目: 値, ... } で struct を作り、vec![ ] で 1 つだけの Vec にして、その場で返す。
        return vec![Piece {
            a: points[0],
            b: points[0],
            ra: r,
            rb: r,
        }];
    }
    // scan は、状態 sum を持ち回しながら値を作る（region.rs で説明済み）。*sum += length の * は、借りた sum の中身を書き換える。Some(値) を返し続ける限り、並びが続く。ここでは、各直線の始まりまでの長さ（足したあとから、その直線の長さを引く）。
    let starts: Vec<f64> = lengths
        .iter()
        .scan(0.0, |sum, length| {
            *sum += length;
            Some(*sum - length)
        })
        .collect();
    // 太さの間隔（長さ）。
    // as f64 は、usize を小数にする。括弧の中の引き算が先。
    let step = total / (radii.len() - 1) as f64;
    // 長さ at の所の半径。区間は mid（区間の真ん中の長さ）で決める。切れ目の上でも、前後の区間で同じ値になる。
    // 引数が 2 つのクロージャ。外の変数 radii と step を、そのまま使う。ブロックの最後の式が戻り値。
    let radius_at = |mid: f64, at: f64| {
        // floor で切り下げ、as usize で番号にし、min で末尾をはみ出さないようにする。
        let i = ((mid / step).floor() as usize).min(radii.len() - 2);
        // as は * より先に効く（i as f64 * step は (i as f64) * step）。radii[i] と radii[i + 1] の間を、割合で結ぶ（線形補間）。
        radii[i] + (at - i as f64 * step) / step * (radii[i + 1] - radii[i])
    };

    // windows(2).zip(...) で、3 つの並び（点の組・長さ・始まり）を、1 つずつ組にする。zip の中に zip があるので、クロージャの引数も |(pair, (length, start))| のように、組の中の組を分けて受け取る（&starts は、Vec を借りた並び）。flat_map は、直線ごとの Vec を 1 本につなぐ（説明済み）。
    points
        .windows(2)
        .zip(lengths.iter().zip(&starts))
        .flat_map(|(pair, (length, start))| {
            // この直線の中（0〜1）にある、太さの変わり目の位置。長さ 0 の直線では NaN になり、取り除かれる。
            // 1..radii.len() - 1 は、1 から（最後の 1 つ手前まで）の範囲。filter(|t| 条件) は、条件に合う要素だけ残す（t は借りた値なので、*t で取り出す）。
            let cuts = (1..radii.len() - 1)
                .map(|i| (i as f64 * step - start) / length)
                .filter(|t| *t > 0.0 && *t < 1.0);
            // once と chain で、0.0、変わり目、1.0 の順につなぐ（curve.rs と同じ形）。
            let ts: Vec<f64> = once(0.0).chain(cuts).chain(once(1.0)).collect();
            // 割合 t で、pair[0] から pair[1] の間の点を返すクロージャ（lerp は線形補間の略）。外の変数 pair を使い、タプルを返す。
            let lerp = |t: f64| {
                (
                    pair[0].0 * (1.0 - t) + pair[1].0 * t,
                    pair[0].1 * (1.0 - t) + pair[1].1 * t,
                )
            };
            // 変わり目の隣り合う 2 つ（t[0] と t[1]）が、1 区間。
            ts.windows(2)
                .map(|t| {
                    let (s0, s1) = (start + t[0] * length, start + t[1] * length);
                    let mid = (s0 + s1) / 2.0;
                    // Piece { 項目: 値 } で、struct を作る。
                    Piece {
                        a: lerp(t[0]),
                        b: lerp(t[1]),
                        ra: radius_at(mid, s0),
                        rb: radius_at(mid, s1),
                    }
                })
                // collect::<Vec<Piece>>() は、集める先の型を ::<> で指定する（turbofish。変数に入れないので、: の型が書けない）。この Vec を、外の flat_map がつなぐ。
                .collect::<Vec<Piece>>()
        })
        .collect()
}

// 2 つの四角 [x0, y0, x1, y1] を合わせる。左上（x0, y0）は lo、右下（x1, y1）は hi で選ぶ（min と max なら、両方を含む四角。max と min なら、重なり）。
// fn(i64, i64) -> i64 は、「i64 を 2 つ受け取って i64 を返す関数」の型。lo と hi には、i64::min や i64::max のように、() を付けない関数の名前を渡す。[i64; 4] は、i64 が 4 つの配列。
fn merge(a: [i64; 4], b: [i64; 4], lo: fn(i64, i64) -> i64, hi: fn(i64, i64) -> i64) -> [i64; 4] {
    [
        // lo(...) と hi(...) は、渡された関数を呼ぶ。4 つの値を [ ] に並べて、配列を返す。
        lo(a[0], b[0]),
        lo(a[1], b[1]),
        hi(a[2], b[2]),
        hi(a[3], b[3]),
    ]
}

// 直線 1 本が 0 でない被覆率を持ちうる画素の四角 [x0, y0, x1, y1]（x1 と y1 は含まない）。画素の中心が、芯から r + 0.5 より近い画素。
// &Piece は、Piece を借りる形。戻り値は、i64 が 4 つの配列。
fn piece_rect(piece: &Piece) -> [i64; 4] {
    let reach = piece.ra.max(piece.rb);

    [
        // min は小さい方。piece.a.0 は、点 a の x。floor で切り下げ、as i64 で整数にする。
        (piece.a.0.min(piece.b.0) - reach - 1.0).floor() as i64,
        (piece.a.1.min(piece.b.1) - reach - 1.0).floor() as i64,
        (piece.a.0.max(piece.b.0) + reach).ceil() as i64,
        (piece.a.1.max(piece.b.1) + reach).ceil() as i64,
    ]
}

// 範囲 window の被覆率を、直線ごとの四角（window に切る）の中だけ調べて、最大を取って返す。調べる画素数の合計が上限を超えたら、何も作らずに断る。
fn paint(pieces: &[Piece], window: [i64; 4]) -> Result<Vec<f64>, StrokeError> {
    // 直線ごとに merge を呼ぶ。i64::max と i64::min を渡すと、2 つの四角の重なりになる。Vec<[i64; 4]> は、四角の Vec。
    let rects: Vec<[i64; 4]> = pieces
        .iter()
        .map(|piece| merge(piece_rect(piece), window, i64::max, i64::min))
        .collect();
    // 各四角の面積（幅 × 高さ。max(0) で、重ならなければ 0）を、sum で全部足す。
    let work: i64 = rects
        .iter()
        .map(|r| (r[2] - r[0]).max(0) * (r[3] - r[1]).max(0))
        .sum();
    if work > MAX_WORK_PIXELS {
        return Err(StrokeError::TooHeavy);
    }
    // 範囲の幅。as usize で、番号に使える整数にする。
    let columns = (window[2] - window[0]) as usize;
    // vec![値; 個数] は、同じ値を個数だけ並べた Vec（image.rs の vec![0; 8] と同じ）。0.0_f64 は、リテラルに _f64 で型を付ける書き方。1 行ずつ左から右の順に並べる。
    let mut cover = vec![0.0_f64; columns * (window[3] - window[1]) as usize];
    // zip で、直線とその四角を組にして、(piece, r) に分けて取り出す（&rects は、Vec を借りた並び）。
    for (piece, r) in pieces.iter().zip(&rects) {
        // r[1]..r[3] は、r[1] から r[3] の手前まで（r[3] は含まない）。
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                // 範囲の中での画素の番号 = 行 × 幅 + 列（region.rs の Mask::get と同じ）。
                let at = (y - window[1]) as usize * columns + (x - window[0]) as usize;
                // 足さずに最大を取る。x as f64 + 0.5 は、画素の中心の x。cover[at] = で、その番号の値を入れ直す。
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
    // if は値を返す式（説明済み）。長さ 0 の直線は 0 で割れないので、t を 0 にする。
    let t = if length2 > 0.0 {
        (((cx - piece.a.0) * dx + (cy - piece.a.1) * dy) / length2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (ex, ey) = (cx - (piece.a.0 + t * dx), cy - (piece.a.1 + t * dy));
    let d = libm::sqrt(ex * ex + ey * ey);
    let r = piece.ra + t * (piece.rb - piece.ra);

    // -r は符号の反転。(-r).max(...) の括弧が要る（-r.max(...) だと、max の結果を反転する）。最後の式が戻り値。
    (r.min(d + 0.5) - (-r).max(d - 0.5)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    // { } の中に名前をまとめて取り込む（説明済み）。MAX_WIDTH_COUNT は、上限ちょうどの個数のテストで使う。
    use super::{MAX_WIDTH, MAX_WIDTH_COUNT, StrokeError, stroke_mask};
    use crate::curve::curve_points;
    use crate::region::{Mask, RegionError};
    // std::f64::consts::PI は、円周率の定数。
    use std::f64::consts::PI;

    // 画像の全部の画素の被覆率の合計（塗った面積）。
    fn area(mask: &Mask, width: u32, height: u32) -> f64 {
        // (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) は、縦 y と横 x の全部の組 (x, y) の並び（move は、内側のクロージャに y を持たせる。golden_make.rs で説明済み）。map(|(x, y)| ...) は、組を分けて受け取る。sum で全部足す。
        (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| mask.get(x, y))
            .sum()
    }

    // 画像の全部の画素の被覆率の最大。
    fn peak(mask: &Mask, width: u32, height: u32) -> f64 {
        // area と同じ並び。最後の fold(0.0, f64::max) で、最大を取る。
        (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| mask.get(x, y))
            .fold(0.0, f64::max)
    }

    // 太さ一定・ぼかし 0 の線の面積が、長さ × 太さ + 円の面積と 1% 以内か確かめる。
    // (f64, f64) は点のタプル。テストの補助関数で、#[test] ではない。
    fn assert_area(a: (f64, f64), b: (f64, f64), thickness: f64) {
        // &[a, b] は、2 点の配列を借りる。&[thickness] は、太さ 1 つの配列。
        let mask = stroke_mask(&[a, b], &[thickness], 0.0, 200, 150).expect("作れる");
        let length = libm::hypot(b.0 - a.0, b.1 - a.1);
        let expected = length * thickness + PI * (thickness / 2.0) * (thickness / 2.0);

        // 次の assert!(条件, メッセージ) は、複数行に書いた形。メッセージの {thickness}・{got}・{expected} は、変数をそのまま埋める。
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
        // 4 点の配列。curve_points は Result を返すので、expect で成功の値を取り出す。
        let curve = [(20.0, 100.0), (70.0, 30.0), (130.0, 120.0), (190.0, 40.0)];
        let line = curve_points(&curve).expect("曲線にできる");
        // 折れ線の長さ = 各直線の長さの合計（windows(2) と sum は説明済み）。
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

        // mask.get(x, y) は、画素の被覆率（region.rs の Mask::get）。f64 を assert_eq! で比べるので、厳密に等しいときだけ通る。1.0 と 0.0 は、丸め誤差の入らない値だけで使う。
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
        // 丸め誤差が入る値は、差の絶対値が小さい（1e-12 は 10 の -12 乗）ことで比べる。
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
        // bounds() は Option<Bounds>。expect で、Some の中身を取り出す。
        let bounds = soft.bounds().expect("範囲がある");
        assert!(bounds.y < 49 && bounds.y + bounds.height > 51);
        // 範囲（芯から、半径 + 画素の半分 + ぼかしの 3σ。四角いぼかしなので、縦と横それぞれ）の外は厳密に 0。
        for y in 0..100 {
            for x in 0..120 {
                // 組を 2 つの変数に分ける（説明済み）。f64::from(x) は、u32 を f64 にする（curve.rs で説明済み）。
                let (dx, dy) = (
                    (f64::from(x) + 0.5 - 55.0).abs() - 25.0,
                    (f64::from(y) + 0.5 - 50.0).abs(),
                );
                if dx.max(0.0).max(dy) > 2.0 + 0.5 + 6.0 + 1.0 {
                    // assert_eq! の 3 つ目の引数は、落ちたときのメッセージ。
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

        // Option<Bounds> を None と比べる（範囲が無い = 値のある画素が無い）。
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

        // [ ... ] の配列を、そのまま for で回す。要素は、どれも Vec<f64>。vec![] は空の Vec（型は、ほかの要素から決まる）。
        for widths in [
            vec![-1.0],
            vec![MAX_WIDTH + 0.5],
            vec![f64::NAN],
            vec![f64::INFINITY],
            vec![3.0, -0.1],
            vec![],
        ] {
            // &widths は、Vec<f64> を借りて、スライスとして渡す。{widths:?} は、落ちたときに入力を見せる。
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
    // Err(StrokeError::Region(RegionError::InvalidFeather)) は、Err の中に Region の形、その中に RegionError の形、と入れ子で書く。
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
        // (0..19).map(|i| if ... else ...) は、偶数番目 (i % 2 == 0) が (0, 0)、奇数番目が (4000, 4000) の点。if は値を返す式なので、クロージャの値になる。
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

    #[test]
    fn 太さが千個なら通り千一個なら誤りになる() {
        // ( , ) の組を 2 つ並べた配列で、2 点の線。
        let line = [(1.0, 1.0), (9.0, 9.0)];
        // vec![値; 個数] で、同じ太さを並べる。
        let ok = vec![1.0; MAX_WIDTH_COUNT];
        // 個数の場所には、MAX_WIDTH_COUNT + 1 のように式も書ける。1.0 は f64 なので、Vec<f64> になる。
        let over = vec![1.0; MAX_WIDTH_COUNT + 1];

        // &line と &ok は借りて渡す（配列と Vec が、&[Point] と &[f64] として渡せる）。0.0 は feather、20, 20 は画像の幅と高さ。is_ok() は、Result が Ok のとき true、Err なら false。
        assert!(stroke_mask(&line, &ok, 0.0, 20, 20).is_ok());
        // assert_eq!(左, 右) の 2 つの引数を、1 行に 1 つずつ書いた形（Err(..) と比べる形は curve.rs と同じ）。
        assert_eq!(
            stroke_mask(&line, &over, 0.0, 20, 20),
            Err(StrokeError::TooManyWidths)
        );
    }
}
