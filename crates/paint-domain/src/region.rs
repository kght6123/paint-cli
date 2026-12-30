// paint region の計算（DESIGN §4・§5・§8）。閉じた多角形（f64）から、ぼかし（feather）付きの被覆率マスクを作る。
// 被覆率は、画素の四角（(x, y) から (x+1, y+1)。真ん中が (x+0.5, y+0.5)）のうち、多角形に入っている面積の割合（0.0〜1.0）。
// 設計書は描画に tiny-skia を想定していたが、使わない。tiny-skia の被覆率は 8bit で粗く（辺が画素の 0.48 でも 0.52 でも同じ 128 になり、半分の三角形は 160 になった）、「50% 以上を当たりとする」境目を決められないため。
// ここでは、辺ごとの面積を足し合わせて被覆率を正確に（f64 で）求める。外のクレートは増やさない（exp は libm）。
// ここは計算だけ。保存や JSON は paint-infra と paint-cli が受け持つ。

// 座標の絶対値の上限。これより大きい座標は、計算があふれないよう断る。
// pub const は、外のクレートからも使える定数。f64 は 64 ビットの小数。1e9 は 10 の 9 乗（1,000,000,000）の書き方。
pub const MAX_COORD: f64 = 1e9;
// feather（ガウスの σ）の上限。σ が大きいと、ぼかしの半径（ceil(3σ)）が画像より大きくなり、計算が重くなる。
pub const MAX_FEATHER: f64 = 1000.0;
// マスクの窓（値を持つ範囲）の画素数の上限。f64 で持つので 1 画素 8 バイト。2^25 画素なら 256 MiB。
// i64 は、負の値も持てる 64 ビットの整数。1 << 25 は、1 を左に 25 ビットずらす（2 の 25 乗 = 33,554,432）。
pub const MAX_MASK_PIXELS: i64 = 1 << 25;
// タイルの一辺（画素）。DESIGN §3 のタイル（256×256）。dry-run が「何枚のタイルに触れるか」を数えるのに使う。
// u32 は、0 以上の 32 ビットの整数。画像の座標（x, y, 幅, 高さ）と同じ型にそろえている。
pub const TILE_SIZE: u32 = 256;

// 被覆率がこの値以上なら「当たり」（設計書 §8-2）。
// pub の無い const は、このファイルの中だけで使う。
const HIT_COVERAGE: f64 = 0.5;
// 計算の丸め誤差（1e-16 くらい）で、ちょうど半分の画素を外さないための許し幅。
const HIT_TOLERANCE: f64 = 1e-9;
// 点から直線までの距離がこれ以下（長さが 1 以上なら、長さに比例して広げる）なら、直線の上にあるとみなす。全部の点が一直線のときだけ、多角形として断る。
const STRAIGHT_TOLERANCE: f64 = 1e-9;
// 被覆率がこれより小さいときは、足し算の丸め誤差とみなして 0 にそろえる（多角形の外を厳密に 0 にするため）。
const SNAP: f64 = 1e-9;

// 点 (x, y)。
// type は別名を付ける（view.rs の Taps と同じ）。(f64, f64) はタプル（値を組にしたもの）。.0 が 1 つめの値（x）、.1 が 2 つめの値（y）。
pub type Point = (f64, f64);

// マスクを作れなかった理由。どれも、頼み方が悪い（入力の誤り）ことを表す。
// derive の意味は error.rs で説明済み。Eq と PartialEq で、テストで == と assert_eq! が使える。
#[derive(Debug, Eq, PartialEq)]
// enum の形は、名前の順に並べる（clippy の決まり）。どの形も値を持たない。
pub enum RegionError {
    InvalidFeather,
    NotFinite,
    OutOfRange,
    TooFewPoints,
    TooLarge,
    ZeroArea,
}

// 画像の中の長方形。x, y は左上、width, height は幅と高さ（画素の単位）。空ではない。
// Copy は、代入や引数に渡したあとも、元の値がそのまま使える印（view.rs の Bbox と同じ。小さい値の型に付ける）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
// pub の付いたフィールドは、外から直接読める・作れる。
pub struct Bounds {
    pub height: u32,
    pub width: u32,
    pub x: u32,
    pub y: u32,
}

impl Bounds {
    /// 2 つの四角の重なり。重ならなければ `None`。
    #[must_use]
    pub fn overlap(self, other: Self) -> Option<Self> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self
            .x
            .saturating_add(self.width)
            .min(other.x.saturating_add(other.width));
        let y1 = self
            .y
            .saturating_add(self.height)
            .min(other.y.saturating_add(other.height));

        (x0 < x1 && y0 < y1).then(|| Self {
            height: y1 - y0,
            width: x1 - x0,
            x: x0,
            y: y0,
        })
    }
}

// 被覆率マスク。bounds の中だけ値を持ち（幅 × 高さ、1 行ずつ左から右、上から下の順）、その外は厳密に 0.0。bounds が None なら、画像の中に値のある画素が無い。
// f64 は NaN（数でない値）があるので Eq を付けられない。PartialEq だけで == は使える。
// Default は、「何も無い」値を Mask::default() で作る機能。bounds は None、values は空の Vec になる（shape_mask が、画像の中に何も無いときに返す）。
#[derive(Clone, Debug, Default, PartialEq)]
// フィールドに pub が無いので、外からは直接作れない（作るのは、このファイルの関数だけ）。Option<Bounds> は Some(範囲) か None。Vec<f64> は f64 を並べた伸びる配列。
pub struct Mask {
    bounds: Option<Bounds>,
    values: Vec<f64>,
}

// 横 x0..x1、縦 y0..y1 の半開区間（x1 と y1 は含まない）の長方形。多角形の外に出ることがあるので、負の値も持てる i64。
#[derive(Clone, Copy)]
// pub の無い struct は、このファイルの中だけで使う。i64 なので負の値も持てる。
struct Rect {
    x0: i64,
    x1: i64,
    y0: i64,
    y1: i64,
}

// 辺を足し込む表の形。width と height は被覆を数える範囲（画素の数）、stride は 1 行の長さ（width + 2。辺が右端に当たっても書き込める余白）。
#[derive(Clone, Copy)]
// 足し込む表の形。表そのものは、別の Vec<f64> が持つ。
struct Grid {
    height: f64,
    stride: usize,
    width: f64,
}

// 計算の段取りをまとめる入れ物。cover は被覆率を数える範囲、out はぼかしたあとの値を持つ範囲、radius はぼかしの半径。
struct Plan {
    cover: Rect,
    out: Rect,
    radius: i64,
}

// impl は error.rs で説明済み。Mask にメソッドを足す。
impl Mask {
    #[must_use]
    // 値を持つ範囲。画像の中に値のある画素が無ければ None。
    // &self は読むだけの借り方。Bounds は Copy なので、そのまま返すとコピーされる。
    pub fn bounds(&self) -> Option<Bounds> {
        // 最後の式（; なし）が戻り値。
        self.bounds
    }

    /// 2 つのマスクを画素ごとに掛けたマスク。値を持つ範囲は 2 つの重なりで、重ならなければ空。
    #[must_use]
    pub fn product(&self, other: &Self) -> Self {
        let Some(window) = self
            .bounds
            .zip(other.bounds)
            .and_then(|(a, b)| a.overlap(b))
        else {
            return Self::default();
        };
        let values = (window.y..window.y + window.height)
            .flat_map(|y| (window.x..window.x + window.width).map(move |x| (x, y)))
            .map(|(x, y)| self.get(x, y) * other.get(x, y))
            .collect();

        Self {
            bounds: Some(window),
            values,
        }
    }

    #[must_use]
    // 画素 (x, y) の値（0.0〜1.0）。範囲の外は、いつも厳密に 0.0。
    pub fn get(&self, x: u32, y: u32) -> f64 {
        // let ... else は、形が合わなければ else の中で関数を抜ける。範囲が無ければ、どの画素も 0.0。
        let Some(bounds) = self.bounds else {
            // return は、関数をここで終えて値を返す。
            return 0.0;
        };
        // checked_sub は、引き算の結果が 0 を下回る（u32 では表せない）なら None、そうでなければ Some(差)。2 つを (a, b) の組にして、組のまま match する。
        match (x.checked_sub(bounds.x), y.checked_sub(bounds.y)) {
            // if の付いた腕（ガード）は、形が合って、さらに条件も true のときだけ選ばれる。&& は「かつ」。dx と dy は、範囲の左上からの距離。
            (Some(dx), Some(dy)) if dx < bounds.width && dy < bounds.height => {
                // values[番号] は、並びの番号の値。as usize は、番号に使える整数への型の変換。1 行ずつ左から右へ並んでいるので、番号 = 行 × 幅 + 列。
                self.values[dy as usize * bounds.width as usize + dx as usize]
            }
            // _ は残り全部（範囲の外）。0.0 を返す。
            _ => 0.0,
        }
    }
}

// Rect にメソッドを足す。
impl Rect {
    // 全方向に n 画素広げる。
    // Self { ... } で、新しい Rect を作る。左と上は n 引き、右と下は n 足す。
    fn grow(self, n: i64) -> Self {
        Self {
            x0: self.x0 - n,
            x1: self.x1 + n,
            y0: self.y0 - n,
            y1: self.y1 + n,
        }
    }

    // 2 つの長方形の重なり。重ならなければ None。
    // self は、借りずに値そのものを受け取る（Rect は Copy なので、呼んだあとも元の値が使える）。Self は Rect のこと。
    fn intersect(self, other: Self) -> Option<Self> {
        let rect = Self {
            // max は、2 つのうち大きいほう。重なりの左端は、2 つの左端の大きいほう。
            x0: self.x0.max(other.x0),
            // min は、小さいほう。重なりの右端は、2 つの右端の小さいほう。
            x1: self.x1.min(other.x1),
            // 縦も同じ。
            y0: self.y0.max(other.y0),
            // 縦も同じ。
            y1: self.y1.min(other.y1),
        };
        // bool の then_some(値) は、true なら Some(値)、false なら None。幅も高さも 1 以上のときだけ、重なりがある。
        (rect.x0 < rect.x1 && rect.y0 < rect.y1).then_some(rect)
    }

    // 画素の数。
    fn pixels(self) -> i64 {
        // 画素の数 = 幅 × 高さ。
        self.width() * self.height()
    }

    // 高さ = 下の端 - 上の端。
    fn height(self) -> i64 {
        self.y1 - self.y0
    }

    // 幅 = 右の端 - 左の端。
    fn width(self) -> i64 {
        self.x1 - self.x0
    }
}

// 画像の中の範囲は、必ず 0 以上で u32 に入る（画像の幅と高さが u32 なので）。
// From は error.rs で説明済み。Rect から Bounds へ変える約束で、Bounds::from(rect) と書ける。
impl From<Rect> for Bounds {
    fn from(rect: Rect) -> Self {
        Self {
            // as u32 は、i64 を u32 に変える型の変換。範囲は画像の中なので、値は 0 以上で u32 に入る。
            height: rect.height() as u32,
            width: rect.width() as u32,
            x: rect.x0 as u32,
            y: rect.y0 as u32,
        }
    }
}

#[must_use]
// 被覆率が 50% 以上なら当たり（内側）。設計書 §8-2。
pub fn is_hit(coverage: f64) -> bool {
    // f64 どうしの比べ（>=）は bool を返す。丸め誤差の許し幅を引いて比べる。
    coverage >= HIT_COVERAGE - HIT_TOLERANCE
}

/// 多角形（閉じた図形。最後の点から最初の点へも辺がある）の被覆率マスクを、幅 width・高さ height の画像の上に作る。ぼかさない。
/// 被覆率は、画素の四角と多角形の重なりの面積の割合。値を持つ範囲は、多角形を囲む画素の範囲を画像の中に切ったもので、その外は厳密に 0。
/// 頂点の並びが時計回りでも反時計回りでも、同じマスクになる。辺が交わる図形は、重なりの数で数える（2 重に囲まれた所は 1 に収める。向きが逆の重なりは打ち消し合う）。8 の字のように、向きが逆の輪が混ざる図形は、どの輪の中も塗られる（被覆率は輪ごとの絶対値）。
/// # Errors
/// 多角形が不正なとき（3 点未満、有限でない、座標が大きすぎる、全部の点が一直線で面積 0）、範囲が `MAX_MASK_PIXELS` を超えるとき。
// &[Point] は、Point の並びを借りる（スライス）。Vec でも配列でも渡せる。
pub fn coverage_mask(polygon: &[Point], width: u32, height: u32) -> Result<Mask, RegionError> {
    // ぼかし（feather）が 0.0 の region_mask と同じ。ぼかさない被覆率マスクを返す。
    region_mask(polygon, 0.0, width, height)
}

/// 範囲 bounds に触れるタイル（`TILE_SIZE` 四方の格子）の数。画像の左上を格子の原点にする。
#[must_use]
// Bounds は Copy（コピーできる）ので、借りずに値で受け取る。#[must_use] は、返す値を使わずに捨てると警告が出る指定。
pub fn tile_count(bounds: Bounds) -> u64 {
    // 1 つの軸で、start から len 画素の範囲が触れるタイルの数。最初のタイルの番号は start / TILE_SIZE、最後は (start + len - 1) / TILE_SIZE。
    // |start, len| ... は、名前のない小さな関数（クロージャ）。変数 across に入れて、横と縦で同じ計算を使い回す。
    // u64 に広げて計算する（u32 のままだと、start + len があふれる）。len が 0 の軸は、触れるタイルが 0 個（0 - 1 の引き算もしない）。
    let across = |start: u32, len: u32| {
        // 幅（高さ）が 0 なら、触れるタイルは 0 個。
        if len == 0 {
            // return は、クロージャをここで終える（0 個）。
            return 0;
        }
        // タイルの一辺（256）を u64 に広げる。
        let tile = u64::from(TILE_SIZE);
        // 最初のタイルの番号。
        let first = u64::from(start) / tile;
        // 最後の画素が入るタイルの番号（u64 なので、足してもあふれず、len が 1 以上なので - 1 も負にならない）。
        let last = (u64::from(start) + u64::from(len) - 1) / tile;
        // 最初から最後までのタイルの数。ブロックの最後の式なので、これがクロージャの値。
        last - first + 1
    };

    // 横のタイルの数 × 縦のタイルの数。
    across(bounds.x, bounds.width) * across(bounds.y, bounds.height)
}

/// 多角形とぼかしから、値を持ちうる範囲（多角形の外接する画素の範囲を、ぼかしの半径 `ceil(3σ)` だけ広げて、画像の中に切ったもの）を返す。マスクは作らない。画像の中に何も無ければ None。
/// # Errors
/// 多角形か feather が不正なとき（3 点未満、有限でない、座標が大きすぎる、全部の点が一直線で面積 0、feather が 0 以上 `MAX_FEATHER` 以下でない）、範囲が `MAX_MASK_PIXELS` を超えるとき。
pub fn region_bounds(
    polygon: &[Point],
    feather: f64,
    width: u32,
    height: u32,
) -> Result<Option<Bounds>, RegionError> {
    // 不正な入力ならここで抜ける。画像の中に何も無ければ Ok(None)。
    let plan = plan(polygon, feather, width, height)?;
    // Option の map は、Some のときだけ中身を変える（None はそのまま None）。値を持つ範囲 out を Bounds にする。
    Ok(plan.map(|plan| Bounds::from(plan.out)))
}

/// 多角形（閉じた図形。最後の点から最初の点へも辺がある）の被覆率マスクを、幅 width・高さ height の画像の上に作る。
/// 被覆率は、画素の四角と多角形の重なりの面積の割合。feather はガウスのぼかしの σ（画素）で、半径 `ceil(3σ)` で打ち切る。その外は厳密に 0。0 ならぼかさない。
/// 頂点の並びが時計回りでも反時計回りでも、同じマスクになる。辺が交わる図形は、重なりの数で数える（2 重に囲まれた所は 1 に収める。向きが逆の重なりは打ち消し合う）。
/// 画像の外にはみ出した部分も、ぼかしの計算には使う（画像の端のぼかしが、外の分だけ弱くならない）。
/// # Errors
/// 多角形か feather が不正なとき（3 点未満、有限でない、座標が大きすぎる、全部の点が一直線で面積 0、feather が 0 以上 `MAX_FEATHER` 以下でない）、範囲が `MAX_MASK_PIXELS` を超えるとき。
pub fn region_mask(
    polygon: &[Point],
    feather: f64,
    width: u32,
    height: u32,
) -> Result<Mask, RegionError> {
    let Some(plan) = plan(polygon, feather, width, height)? else {
        return Ok(Mask {
            bounds: None,
            values: Vec::new(),
        });
    };
    // 変数 coverage と関数 coverage は同じ名前。関数は ( ) を付けた呼び出しで見分ける。
    let coverage = coverage(polygon, &plan);
    // ぼかす（半径 0 なら、ぼかさずに被覆率をそのまま使う）。
    let values = smooth(coverage, &plan, feather);

    Ok(Mask {
        bounds: Some(Bounds::from(plan.out)),
        values,
    })
}

// 被覆率を自分で数える図形（線など）の、ぼかし付きマスクを作る。bbox は、図形を囲む画素の範囲 [x0, y0, x1, y1]（x1 と y1 は含まない）。
// count は、被覆率を数える範囲 [x0, y0, x1, y1]（画像の外に出ることもある）を受け取り、その範囲の被覆率を、1 行ずつ左から右、上から下の順に返す。
// 範囲の決め方・大きさの上限・ぼかし・値を持つ範囲は、region_mask と同じ。
// pub(crate) は、このクレートの中だけに見せる（view.rs で説明済み）。<E: From<RegionError>> は、型の引数。E は呼ぶ側が決めるエラーの型で、: の後ろは E が満たす条件（RegionError から From で直せること）。だから、中の ? が RegionError を E に変えられる（error.rs の From と同じ仕組み）。
pub(crate) fn shape_mask<E: From<RegionError>>(
    bbox: [i64; 4],
    feather: f64,
    // (u32, u32) は、幅と高さの組（タプル）。size.0 が幅、size.1 が高さ。
    size: (u32, u32),
    // impl FnOnce(引数) -> 戻り値 は、「1 回だけ呼べる関数（クロージャ）」を受け取る型（check.rs で説明済み）。[i64; 4] の範囲を受け取り、被覆率の Vec か、E の失敗を返す。
    count: impl FnOnce([i64; 4]) -> Result<Vec<f64>, E>,
) -> Result<Mask, E> {
    // 不正なら、? が RegionError を E に変えて、ここで抜ける。
    let radius = feather_radius(feather)?;
    // 同じ名前 bbox で隠す（説明済み）。bbox[0]〜bbox[3] の配列を、名前つきの Rect にする。
    let bbox = Rect {
        x0: bbox[0],
        x1: bbox[2],
        y0: bbox[1],
        y1: bbox[3],
    };
    // ? で Result を開け、let ... else で、Some のときだけ中身を plan に取り出す（None なら else）。
    let Some(plan) = plan_window(bbox, radius, size.0, size.1)? else {
        // Mask::default() は、空のマスク（範囲なし）。画像の中に何も無いので、count は呼ばない。
        return Ok(Mask::default());
    };
    // Rect は Copy なので、plan の中の cover をコピーして取り出す。
    let cover = plan.cover;
    // 引数のクロージャ count も、関数と同じ count(...) で呼ぶ（FnOnce なので、呼べるのは 1 回だけ）。4 つの値を [ ] の配列にして渡し、失敗なら ? で E のまま抜ける。
    let coverage = count([cover.x0, cover.y0, cover.x1, cover.y1])?;

    // region_mask と同じ形でマスクを返す。smooth が、被覆率をぼかす。
    Ok(Mask {
        bounds: Some(Bounds::from(plan.out)),
        values: smooth(coverage, &plan, feather),
    })
}

// 辺を表に足し込む。1 行の中の、辺が通る x の範囲 xa..xb と、その行で辺が通る高さ d（下向きの辺は正、上向きは負）から、各画素に「そこから右の被覆率がどれだけ増えるか」を足す。
// あとで行ごとに左から足し算（累積和）すると、各画素の被覆率になる。画素の中で辺が斜めに通るときは、台形の面積で割り振る。
// &mut [f64] は、f64 の並びを、書き換える形で借りる（スライス）。書き換えは呼んだ側の並びに反映される。
fn spread(row: &mut [f64], d: f64, xa: f64, xb: f64) {
    // if は値を返す式。(小さい方, 大きい方) の組を、2 つの変数にその場で分けて受け取る。
    let (x0, x1) = if xa < xb { (xa, xb) } else { (xb, xa) };
    // floor は小数を切り下げる（1.7 は 1.0）。as usize で、並びの番号に使える整数にする。
    let first = x0.floor() as usize;
    // ceil は小数を切り上げる（1.2 は 2.0）。辺が通る最後の画素の次の番号。
    let end = x1.ceil() as usize;
    // 辺が 1 画素の中に収まるとき。
    if end <= first + 1 {
        // row を、そのまま呼んだ先に渡す（書き換える借り方を、一時的に貸す）。
        spread_narrow(row, d, first, 0.5 * (xa + xb) - x0.floor());
    } else {
        spread_wide(row, d, x0, x1);
    }
}

// 辺が 1 画素（first）の中に収まるとき。mid は、画素の左端から辺の真ん中までの距離。辺の左側（1 - mid の割合）はこの画素に、右側は次の画素に足す。
// mid は 0.0〜1.0。
fn spread_narrow(row: &mut [f64], d: f64, first: usize, mid: f64) {
    // row[番号] は並びの 1 つの値。+= は、足して入れ直す。
    row[first] += d - d * mid;
    // 次の画素にも足す。
    row[first + 1] += d * mid;
}

// 辺が複数の画素にまたがるとき（x0 から x1）。辺が各画素を通る長さに応じて、台形の面積を割り振る。s は、x の 1 画素あたりに辺が進む高さの割合。
// 辺が通る画素ごとに、台形の面積を足す。
fn spread_wide(row: &mut [f64], d: f64, x0: f64, x1: f64) {
    let first = x0.floor() as usize;
    let end = x1.ceil() as usize;
    // x が 1 進むあいだに、辺が縦に進む割合。
    let s = 1.0 / (x1 - x0);
    let left = x0 - x0.floor();
    let right = x1 - x1.ceil() + 1.0;
    let area_first = 0.5 * s * (1.0 - left) * (1.0 - left);
    let area_last = 0.5 * s * right * right;
    let area_second = s * (1.5 - left);
    // as f64 で小数にしてから引く（整数どうしの引き算が 0 を下回ると、エラーになるので）。
    let area_rest = area_second + (end as f64 - first as f64 - 3.0) * s;
    // 辺が最初に触れる画素の分。
    row[first] += d * area_first;
    // 辺が 2 画素にまたがるとき。
    if end == first + 2 {
        row[first + 1] += d * (1.0 - area_first - area_last);
    } else {
        row[first + 1] += d * (area_second - area_first);
        // &mut row[a..b] は、並びの a 番から b の手前までを、書き換える形で借りる（範囲のスライス）。for で 1 つずつ取り出す。a..b は a から b の手前まで。
        for cell in &mut row[first + 2..end - 1] {
            // * は、借りた値の中身を指す。借りた画素の値に足す。
            *cell += d * s;
        }
        // 最後の 1 つ手前の画素の分。
        row[end - 1] += d * (1.0 - area_rest - area_last);
    }
    // 辺が最後に触れる画素の分。
    row[end] += d * area_last;
}

// 縦に伸びる辺（p と q の線分）を、上下の範囲を表の高さに切って、行ごとに足し込む。x は 0〜width に収まっている前提。
// acc は、全部の行を 1 本につないだ表。Grid は Copy なので、渡したあとも使える。
fn add_line(acc: &mut [f64], grid: Grid, p: Point, q: Point) {
    // 高さが同じ（横に伸びる辺）なら、足すものは無い。
    if p.1 == q.1 {
        return;
    }
    // 3 つの値の組を受け取る。p が上なら下向き（向き 1.0）、q が上なら上向き（-1.0）。上の点を top、下の点を bottom にそろえる。
    let (dir, top, bottom) = if p.1 < q.1 { (1.0, p, q) } else { (-1.0, q, p) };
    // 表の上（y = 0）より上は切る。
    let y_start = top.1.max(0.0);
    // 表の下より下は切る。
    let y_end = bottom.1.min(grid.height);
    if y_start >= y_end {
        return;
    }
    // y の高さでの辺の x。端の y では、割り算の結果が 0 か 1 になるので、傾きが急でも NaN にならない。
    // |引数| { 式 } はクロージャ（その場で書く無名関数）。外の変数（top、bottom、grid）をそのまま使える。
    let x_at = |y: f64| {
        // 辺の上の端から下の端までの、何割の所か（0.0〜1.0）。
        let t = (y - top.1) / (bottom.1 - top.1);
        // clamp は、範囲の外の値を端に寄せる（color.rs で説明済み）。表の左右の外に出た x は、端に収める。
        (top.0 + t * (bottom.0 - top.0)).clamp(0.0, grid.width)
    };
    // 辺が通る行を、上から 1 行ずつ。
    for row in y_start.floor() as usize..y_end.ceil() as usize {
        // この行の中で、辺が入る高さ（上）。
        let y0 = (row as f64).max(y_start);
        // この行の中で、辺が出る高さ（下）。
        let y1 = (row as f64 + 1.0).min(y_end);
        // 表のこの行だけを、書き換える形で借りる。
        let line = &mut acc[row * grid.stride..(row + 1) * grid.stride];
        // この行で辺が通る高さ（向きつき）と、入る所・出る所の x を渡す。
        spread(line, (y1 - y0) * dir, x_at(y0), x_at(y1));
    }
}

// 辺 a→b を表に足し込む。x が 0 と width をまたぐ辺は、そこで分ける。はみ出した部分は、add_line が x を 0 か width に収めるので、左は x = 0 の縦線（右の画素すべてに効く）、右は width の縦線（見える画素には効かない）になる。
// 辺は、点 a から点 b まで。
fn add_edge(acc: &mut [f64], grid: Grid, a: Point, b: Point) {
    // [a, b] は配列。mut は、あとで書き換える変数。
    let mut cuts: Vec<Point> = [0.0, grid.width]
        // into_iter は、中身を 1 つずつ取り出す形にする。
        .into_iter()
        // filter は、条件が true の要素だけ残す。a と b が bound の反対側にあると、2 つの差の積が負になる。つまり、辺が bound をまたぐ。
        .filter(|bound| (a.0 - bound) * (b.0 - bound) < 0.0)
        // map は 1 つずつ別の値にする。またぐ点（x は bound、y は辺の上の同じ割合の所）の組にする。
        .map(|bound| (bound, a.1 + (bound - a.0) / (b.0 - a.0) * (b.1 - a.1)))
        // collect で、Vec にまとめる。
        .collect();
    // sort_by は、比べ方を渡して並べ替える。a から x が近い順にする（abs は絶対値）。total_cmp は、f64 の大小を「小さい・等しい・大きい」で返す。
    cuts.sort_by(|p, q| (p.0 - a.0).abs().total_cmp(&(q.0 - a.0).abs()));
    // insert(位置, 値) は、その位置に差し込む。0 は先頭。
    cuts.insert(0, a);
    // push は、最後に足す。これで a、またぐ点、b の順になる。
    cuts.push(b);
    // windows(2) は、隣り合う 2 つずつを順に取り出す（[a, c]、[c, b] のように）。
    for pair in cuts.windows(2) {
        // pair[0] と pair[1] は、分けた辺の両端。
        add_line(acc, grid, pair[0], pair[1]);
    }
}

// 多角形の全部の辺を表に足し込んで、返す。範囲 rect の左上を (0, 0) にずらして計算する。
// 足し込んだ表を、持ち主ごと返す。
fn accumulate(polygon: &[Point], rect: Rect, grid: Grid) -> Vec<f64> {
    // vec![値; 個数] は、同じ値を個数だけ並べた Vec を作るマクロ。全部 0.0 の表から始める。
    let mut acc = vec![0.0; grid.stride * rect.height() as usize];
    // rect の左上。i64 を f64 に変えて組にする。
    let origin = (rect.x0 as f64, rect.y0 as f64);
    // 全部の点を、左上が (0, 0) になるようにずらす。
    let shifted: Vec<Point> = polygon
        // iter は、借りて 1 つずつ取り出す形にする。
        .iter()
        // 各点から左上を引く。
        .map(|point| (point.0 - origin.0, point.1 - origin.1))
        .collect();
    // enumerate は、要素に 0 からの番号を付ける。(index, a) の組を、その場で分けて受け取る。
    for (index, a) in shifted.iter().enumerate() {
        // &mut acc は、書き換える形で貸す。*a は、借りた点の値を取り出す。% は余り。最後の点の次は最初の点に戻る（閉じた図形）。
        add_edge(&mut acc, grid, *a, shifted[(index + 1) % shifted.len()]);
    }
    // 最後の式が戻り値。足し込んだ表を返す。
    acc
}

// 被覆率を数える範囲の、画素ごとの被覆率（0.0〜1.0）。辺の足し込みを、行ごとに左から累積和にして、絶対値を取る。時計回りでも反時計回りでも同じになる。
// plan は借りるだけ。
fn coverage(polygon: &[Point], plan: &Plan) -> Vec<f64> {
    // i64 を usize に変える。
    let width = plan.cover.width() as usize;
    let grid = Grid {
        height: plan.cover.height() as f64,
        stride: width + 2,
        width: width as f64,
    };
    // 足し込んだ表。まだ「行ごとの足し算の前」の値。
    let acc = accumulate(polygon, plan.cover, grid);

    // chunks(n) は、n 個ずつに区切る（ここでは 1 行ずつ）。
    acc.chunks(grid.stride)
        // flat_map は、要素ごとに作った並びを、1 本の並びにつなぐ。
        .flat_map(|row| {
            // [..width] は先頭から width の手前まで（右の余白を除く）。scan は、途中の値（sum）を持ち回りながら、1 つずつ別の値にする。ここでは左からの累積和。sum は借りた状態、value は各要素の借り。
            row[..width].iter().scan(0.0, |sum, value| {
                // 足し込んだ値を左から足していくと、各画素の被覆率になる。
                *sum += value;
                // scan のクロージャは、Some(出す値) を返す。足した値の絶対値を取る（abs）。時計回りの輪は正、反時計回りの輪は負になるので、絶対値にすれば、どちらの向きの輪も同じ被覆率になる（8 の字のように、向きが逆の輪が 1 つの図形に混ざっていても、両方が塗られる）。
                Some(snap(sum.abs()))
            })
        })
        .collect()
}

// 0 のすぐ近くの値（と、範囲の外にはみ出した負の値）を 0 にそろえ、1 を超えた値は 1 に収める。
// if ... else は値を返す式。
fn snap(value: f64) -> f64 {
    if value < SNAP { 0.0 } else { value.min(1.0) }
}

// ガウスの重み。中心から d 画素離れた所の重みは exp(-d²/2σ²)。-radius〜radius の 2×radius+1 個を、合計が 1 になるようにそろえる。半径 0（ぼかさない）なら [1.0]。
// ガウスの重みの並びを返す。
fn kernel(feather: f64, radius: i64) -> Vec<f64> {
    if radius == 0 {
        // 半径 0（ぼかさない）の重みは 1 つだけで、1.0。
        return vec![1.0];
    }
    // a..=b は、a から b まで（b も含む）の範囲。-radius は符号を反転する。
    let weights: Vec<f64> = (-radius..=radius)
        // libm::exp は e のべき乗（環境によらず同じ結果）。(d * d) as f64 は、整数を小数に変える。
        .map(|d| libm::exp(-((d * d) as f64) / (2.0 * feather * feather)))
        .collect();
    // 重みの合計。
    let total: f64 = weights.iter().sum();
    // 合計で割って、合計が 1 になるようにそろえる。
    weights.iter().map(|weight| weight / total).collect()
}

// 重みの並び kernel を、start から始まる値の並び（長さ len）に重ねて、掛けて足す。値の並びの外は 0 として数える。
// impl Fn(usize) -> f64 は、「usize を受け取って f64 を返す関数」なら何でも渡せる（クロージャを受け取る）。値の並び自体は、受け取らない。
fn tap_sum(kernel: &[f64], start: i64, len: i64, value: impl Fn(usize) -> f64) -> f64 {
    kernel
        .iter()
        .enumerate()
        // (tap, weight) は、enumerate が付けた番号と、重みの借り。
        .map(|(tap, weight)| {
            // 重ねる先の番号。
            let at = start + tap as i64;
            // 範囲の contains は、値が範囲の中かどうか。範囲の外は 0 として数える。
            if (0..len).contains(&at) {
                // 重み × その番号の値。value は、受け取った関数。
                weight * value(at as usize)
            } else {
                0.0
            }
        })
        .sum()
}

// 被覆率を、ぼかして範囲 out の値にする。半径が 0 なら、ぼかしの計算（横と縦の掛け算と足し算）をせず、被覆率をそのまま返す（重みが [1.0] だけのぼかしは、値を変えないので、結果は同じ）。範囲 cover と out も、半径 0 では同じ。
// coverage は、持ち主ごと受け取る（そのまま返すとき、複製しない）。
fn smooth(coverage: Vec<f64>, plan: &Plan, feather: f64) -> Vec<f64> {
    // 半径が 0 のときは、ぼかさない。
    if plan.radius == 0 {
        // 被覆率の Vec を、そのまま返す（持ち主ごと渡されたので、複製しない）。
        return coverage;
    }

    // &kernel(...) は、関数が返した値を、一時的に借りて渡す。
    blur(&coverage, plan, &kernel(feather, plan.radius))
}

// 被覆率 coverage（範囲 cover）を、横→縦の順にぼかして、範囲 out の値にする。ぼかしは、横と縦に分けて 1 次元ずつ掛けても、2 次元のガウスと同じ。
// coverage は、cover の範囲の被覆率。返すのは、out の範囲の値。
fn blur(coverage: &[f64], plan: &Plan, kernel: &[f64]) -> Vec<f64> {
    // 組にして、2 つの変数にまとめて入れる（Rect は Copy）。
    let (cover, out) = (plan.cover, plan.out);
    let (cover_w, cover_h) = (cover.width(), cover.height());
    let out_w = out.width();
    let radius = plan.radius;
    // 横にぼかす。行は cover の全部、列は out の範囲だけ。
    // 横にぼかした結果。cover_h 行 × out_w 列。
    let across: Vec<f64> = (0..cover_h)
        // 行と列の全部の組を、上から下、左から右の順に並べる。move は、クロージャが row を自分の中へ移して持つ指定。
        .flat_map(|row| (0..out_w).map(move |col| (row, col)))
        .map(|(row, col)| {
            // この画素の重みの並びが、cover の中のどこから始まるか（半径だけ左）。
            let start = out.x0 + col - radius - cover.x0;
            // |x| ... は、tap_sum が x 番目の値を欲しがるたびに呼ばれるクロージャ。
            tap_sum(kernel, start, cover_w, |x| {
                // cover の row 行目の x 列目。
                coverage[(row * cover_w) as usize + x]
            })
        })
        .collect();

    // 縦にぼかす。行も列も out の範囲。
    (0..out.height())
        // 縦も同じ組み立て。
        .flat_map(|row| (0..out_w).map(move |col| (row, col)))
        .map(|(row, col)| {
            // 縦の、重みの並びの始まり。
            let start = out.y0 + row - radius - cover.y0;
            tap_sum(kernel, start, cover_h, |y| {
                across[y * out_w as usize + col as usize]
            })
            // 足し算の誤差で 1 をわずかに超えた値を、1 に収める。
            .clamp(0.0, 1.0)
        })
        .collect()
}

// 多角形を確かめる。全部の点が同じ直線の上にある（一直線）ときだけ、ZeroArea として断る。面積が 0 でも、8 の字のように左右の輪が打ち消し合うだけの図形や、とげのように行って戻る形は、断らない（8 の字は輪がそれぞれ塗られ、とげは被覆率が全部 0 のマスクになる）。
// Result<(), RegionError> は、成功なら () （値なし）、失敗なら RegionError。
fn check(polygon: &[Point]) -> Result<(), RegionError> {
    // len は要素の数。
    if polygon.len() < 3 {
        return Err(RegionError::TooFewPoints);
    }
    if polygon
        .iter()
        // any は、1 つでも条件に合えば true。! は反転、|| は「または」。is_finite は、無限大でも NaN でもないこと。
        .any(|point| !point.0.is_finite() || !point.1.is_finite())
    {
        return Err(RegionError::NotFinite);
    }
    if polygon
        .iter()
        // abs は絶対値。
        .any(|point| point.0.abs() > MAX_COORD || point.1.abs() > MAX_COORD)
    {
        return Err(RegionError::OutOfRange);
    }
    // 全部の点が一直線の上にあるときだけ断る。
    if is_straight(polygon) {
        return Err(RegionError::ZeroArea);
    }

    // Ok(()) は、値の無い成功。
    Ok(())
}

// 全部の点が、1 本の直線の上にあるか（幅が 0 の図形）。最初の点から一番遠い点を選び、その向きと各点の外積を、遠い点までの長さで割る（点から直線までの距離）。距離がどれも許容差（STRAIGHT_TOLERANCE、長さに応じて広がる）以下なら一直線。全部が同じ点でも、一直線とみなす。
fn is_straight(polygon: &[Point]) -> bool {
    // 先頭の点。3 点以上と確かめ済みなので、ある。
    let base = polygon[0];
    // 点から base への距離の 2 乗。
    let distance = |point: &Point| {
        let (dx, dy) = (point.0 - base.0, point.1 - base.1);
        dx * dx + dy * dy
    };
    // max_by は、比べ方（total_cmp は f64 を全順序で比べる）で一番大きい要素を返す。unwrap_or は、無いとき（起きない）の代わりの値。
    let far = polygon
        // iter は、借りて 1 つずつ取り出す形にする。
        .iter()
        // copied は、借りた点を値のコピーにする（Point は Copy）。
        .copied()
        // 距離が一番大きい点。
        .max_by(|a, b| distance(a).total_cmp(&distance(b)))
        // Option を値に直す。無ければ base（点があるので起きない）。
        .unwrap_or(base);
    // base から far までの長さ（libm::sqrt は平方根。環境によらず同じ結果）。全部が同じ点なら 0。
    let length = libm::sqrt(distance(&far));
    // all は、全部の要素が条件に合えば true。外積は、base から far への向きと、base から各点への向きの、面積の 2 倍。
    polygon.iter().all(|point| {
        // 外積。一直線なら 0。
        let cross = (far.0 - base.0) * (point.1 - base.1) - (point.0 - base.0) * (far.1 - base.1);
        // 外積を length で割ると、点から直線までの距離。それが STRAIGHT_TOLERANCE（長さが 1 以上なら、長さに比例して広げる）以下なら、一直線の上とみなす。外積のまま比べると、座標が大きいほど、丸め誤差で一直線なのに外れてしまう。length が 0 なら cross も 0 なので、<= で比べて、全部同じ点を一直線にする。
        cross.abs() <= STRAIGHT_TOLERANCE * length * length.max(1.0)
    })
}

// feather（ガウスの σ）を確かめて、ぼかしの半径 ceil(3σ) を返す。0 以上 MAX_FEATHER 以下の数だけ受け付ける（NaN と無限大は範囲に入らないので断られる）。
// feather は NaN のこともあるので、範囲に入るかで確かめる。
fn feather_radius(feather: f64) -> Result<i64, RegionError> {
    // 0.0..=MAX_FEATHER は、0.0 から MAX_FEATHER まで（含む）の範囲。contains は、範囲の中か。NaN と無限大は、範囲の外になる。
    if !(0.0..=MAX_FEATHER).contains(&feather) {
        return Err(RegionError::InvalidFeather);
    }

    // 2σ² が 0 に潰れる（アンダーフロー）ほど小さい feather は、重みが 0÷0 で NaN になる。ぼかしの極限は「ぼかさない」なので、半径 0 にする。
    if 2.0 * feather * feather == 0.0 {
        return Ok(0);
    }
    // σ の 3 倍を切り上げた画素数が、半径。
    Ok((3.0 * feather).ceil() as i64)
}

// 多角形を囲む画素の範囲（小数の座標を、外側の整数に切り上げ・切り下げる）。
fn pixel_rect(polygon: &[Point]) -> Rect {
    // select は、点から x か y を選ぶ関数。選んだ値の最小と最大を返す。
    // fn(&Point) -> f64 は、「点を借りて f64 を返す関数」の型。クロージャに、関数を渡せる。
    let extent = |select: fn(&Point) -> f64| {
        // fold(初めの値, 関数) は、並びを 1 つの値にまとめる。f64::INFINITY（無限大）から始めて、f64::min（小さい方を残す関数）で順に比べると、最小値になる。
        let min = polygon.iter().map(select).fold(f64::INFINITY, f64::min);
        // 負の無限大から始めて、大きい方を残すと、最大値になる。
        let max = polygon.iter().map(select).fold(f64::NEG_INFINITY, f64::max);
        // 最小は切り下げ、最大は切り上げて、外側の整数にする。
        (min.floor() as i64, max.ceil() as i64)
    };
    // |point| point.0 は、点の x を取り出す関数。
    let (x0, x1) = extent(|point| point.0);
    // y も同じ。
    let (y0, y1) = extent(|point| point.1);

    // 名前だけ書くと、同じ名前の変数が入る（省略の書き方）。
    Rect { x0, x1, y0, y1 }
}

// 計算の段取りを決める。画像の中に値のある画素が無ければ None。範囲が大きすぎれば断る。
fn plan(
    polygon: &[Point],
    feather: f64,
    width: u32,
    height: u32,
) -> Result<Option<Plan>, RegionError> {
    // feather が不正なら、ここで抜ける。
    let radius = feather_radius(feather)?;
    // 多角形が不正なら、ここで抜ける。確かめるのは実行の文なので、このあとの let は plan_rect に分ける。
    check(polygon)?;

    // 確かめ済みの多角形と半径で、範囲と段取りを作る。最後の式なので、その結果をそのまま返す。
    plan_rect(polygon, radius, width, height)
}

// 多角形を囲む範囲を、半径だけ広げて画像の中に切って、段取りにする（多角形と feather は確かめ済み）。
fn plan_rect(
    polygon: &[Point],
    radius: i64,
    width: u32,
    height: u32,
) -> Result<Option<Plan>, RegionError> {
    // pixel_rect(polygon) で多角形の範囲を作り、plan_window に渡すだけ。最後の式なので、その結果をそのまま返す。
    plan_window(pixel_rect(polygon), radius, width, height)
}

// 図形を囲む範囲 bbox を、半径だけ広げて画像の中に切って、段取りにする。
// plan_rect の本体を取り出した関数。多角形ではなく範囲 bbox（Rect）を直接受け取るので、shape_mask からも呼べる。
fn plan_window(
    bbox: Rect,
    radius: i64,
    width: u32,
    height: u32,
) -> Result<Option<Plan>, RegionError> {
    let canvas = Rect {
        x0: 0,
        x1: i64::from(width),
        y0: 0,
        y1: i64::from(height),
    };
    // 値を持つ範囲は、多角形の範囲を半径だけ広げて、画像の中に切ったもの。被覆率を数える範囲は、多角形の範囲を、画像を半径だけ広げたものに切ったもの（画像の外の被覆率も、端のぼかしに効くため）。
    // 多角形の範囲を半径だけ広げて、画像の中に切る。
    let out = bbox.grow(radius).intersect(canvas);
    // 画像を半径だけ広げた範囲の中で、多角形の範囲を切る。
    let cover = bbox.intersect(canvas.grow(radius));
    // 2 つの Option を組にして、両方 Some のときだけ中身を取り出す（どちらかが None なら、値のある画素は無い）。
    let (Some(out), Some(cover)) = (out, cover) else {
        return Ok(None);
    };
    // メモリを確保する前に、どちらの範囲も大きすぎないか確かめる。
    if out.pixels() > MAX_MASK_PIXELS || cover.pixels() > MAX_MASK_PIXELS {
        return Err(RegionError::TooLarge);
    }

    // 段取りに、広げた範囲と半径も入れる。
    Ok(Some(Plan { cover, out, radius }))
}

#[cfg(test)]
mod tests {
    // use super::名前 は、1 つ上のモジュール（このファイルの本体）の名前を使う。
    use super::{
        Bounds, MAX_FEATHER, Mask, Plan, Rect, RegionError, coverage_mask, is_hit, plan,
        region_bounds, region_mask, smooth, tile_count,
    };

    // 一辺 10 の四角（左上 (2, 3)、右下 (12, 13)）。
    // テストの補助の関数。Vec<(f64, f64)> は、点の並び。
    fn square() -> Vec<(f64, f64)> {
        // vec![...] は、値を並べた Vec を作るマクロ。
        vec![(2.0, 3.0), (12.0, 3.0), (12.0, 13.0), (2.0, 13.0)]
    }

    // 点 (px, py) が多角形の中か（偶奇の規則。半直線を右に伸ばして、辺と交わる数が奇数なら中）。細かい数え上げの照合用。
    // bool は、真か偽。
    fn inside(polygon: &[(f64, f64)], px: f64, py: f64) -> bool {
        // mut は、あとで書き換える変数。
        let mut hit = false;
        for (index, a) in polygon.iter().enumerate() {
            // 次の点。最後は最初に戻る。
            let b = polygon[(index + 1) % polygon.len()];
            // 辺が、点の高さ py をまたぎ、かつ交わる所が点より右にあるとき。
            if (a.1 > py) != (b.1 > py) && px < a.0 + (py - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                // ! は反転。交わるたびに、中と外を入れ替える。
                hit = !hit;
            }
        }
        // 最後の式が戻り値。
        hit
    }

    #[test]
    fn 四角の中は1で外は0になる() {
        // expect("...") は、失敗なら説明を出してテストを落とす（テストの中だけ使ってよい）。
        let mask = coverage_mask(&square(), 20, 20).expect("作れる");

        // assert_eq! は、2 つの値が等しいか確かめる。四角の内側は、ちょうど 1.0。
        assert_eq!(mask.get(2, 3), 1.0);
        assert_eq!(mask.get(11, 12), 1.0);
        assert_eq!(mask.get(1, 3), 0.0);
        assert_eq!(mask.get(12, 3), 0.0);
        assert_eq!(mask.get(5, 13), 0.0);
        assert_eq!(mask.get(5, 2), 0.0);
    }

    #[test]
    fn 辺が画素の真ん中を通るとき被覆率はちょうど半分で当たりになる() {
        // 左の辺が x = 2.5（画素 2 の真ん中）にある四角。
        let polygon = vec![(2.5, 0.0), (6.0, 0.0), (6.0, 4.0), (2.5, 4.0)];

        let mask = coverage_mask(&polygon, 8, 4).expect("作れる");

        assert_eq!(mask.get(2, 1), 0.5);
        // assert! は、式が true か確かめる。
        assert!(is_hit(mask.get(2, 1)));
        assert_eq!(mask.get(3, 1), 1.0);
    }

    #[test]
    fn 被覆率が半分に少し足りなければ外れで少し多ければ当たる() {
        let just_under = vec![(2.51, 0.0), (6.0, 0.0), (6.0, 4.0), (2.51, 4.0)];
        let just_over = vec![(2.49, 0.0), (6.0, 0.0), (6.0, 4.0), (2.49, 4.0)];

        let under = coverage_mask(&just_under, 8, 4).expect("作れる");
        let over = coverage_mask(&just_over, 8, 4).expect("作れる");

        // 小数の == は誤差で外れることがあるので、差の絶対値（abs）が小さいかで確かめる。
        assert!((under.get(2, 1) - 0.49).abs() < 1e-12);
        // ! は反転。当たりではない。
        assert!(!is_hit(under.get(2, 1)));
        assert!((over.get(2, 1) - 0.51).abs() < 1e-12);
        assert!(is_hit(over.get(2, 1)));
    }

    #[test]
    // 1 つの画素だけでなく、画像の全部の画素で、当たりが「被覆率 50% 以上」と一致する（内側の 1.0、半分の 0.5、外側の 0.0 が混ざる）。
    fn 全部の画素の内外判定は被覆率が半分以上かどうかと一致する() {
        // 直角三角形。斜めの辺（x + y = 4）が、x + y = 3 の画素をちょうど半分ずつ切る。
        let polygon = vec![(0.0, 0.0), (4.0, 0.0), (0.0, 4.0)];

        let mask = coverage_mask(&polygon, 6, 6).expect("作れる");

        // 0..6_u32 は 0 から 5 までの範囲。_u32 は、数を u32 と決める書き方（mask.get が u32 を受け取るため）。
        for y in 0..6_u32 {
            for x in 0..6_u32 {
                // x + y が 3 以下の画素は被覆率 0.5 以上（当たり）。4 以上は 0（外れ）。
                // assert_eq!(左, 右, "説明") は、左と右が等しいか確かめる。3 つ目は、落ちたときに出す文（どの画素か）。
                assert_eq!(is_hit(mask.get(x, y)), x + y <= 3, "({x}, {y})");
            }
        }
    }

    #[test]
    fn 半分から許容差1e9の内側だけ当たりでそれより外は外れ() {
        // 許容差は 1e-9。ちょうど 0.5 より 5e-10 少ないのは当たり、2e-9 少ないのは外れ。
        assert!(is_hit(0.5 - 5e-10));
        assert!(!is_hit(0.5 - 2e-9));
        assert!(is_hit(0.5));
        // 多角形の辺を、画素の真ん中（2.5）から 4e-10 だけ右にずらす。被覆率は 0.5 より 4e-10 少ない（許容差の内側）。
        let inside = vec![
            (2.5 + 4e-10, 0.0),
            (6.0, 0.0),
            (6.0, 4.0),
            (2.5 + 4e-10, 4.0),
        ];
        // 3e-9 ずらすと、0.5 より 3e-9 少なく、許容差の外。
        let outside = vec![(2.5 + 3e-9, 0.0), (6.0, 0.0), (6.0, 4.0), (2.5 + 3e-9, 4.0)];

        let hit = coverage_mask(&inside, 8, 4).expect("作れる");
        let miss = coverage_mask(&outside, 8, 4).expect("作れる");

        assert!(hit.get(2, 1) < 0.5);
        assert!(is_hit(hit.get(2, 1)));
        assert!(miss.get(2, 1) < 0.5 - 1e-9);
        assert!(!is_hit(miss.get(2, 1)));
    }

    #[test]
    fn 斜めの辺は重なった面積どおりの被覆率になる() {
        // 直角三角形（面積 8）。対角線が (0,0)〜(4,4) の画素を半分ずつ切る。
        let polygon = vec![(0.0, 0.0), (4.0, 0.0), (0.0, 4.0)];

        let mask = coverage_mask(&polygon, 4, 4).expect("作れる");

        assert!((mask.get(0, 0) - 1.0).abs() < 1e-12);
        assert!((mask.get(3, 0) - 0.5).abs() < 1e-12);
        assert!((mask.get(2, 1) - 0.5).abs() < 1e-12);
        assert_eq!(mask.get(3, 3), 0.0);
        // (0..4) は、0 から 3 までの範囲。
        let total: f64 = (0..4)
            // 縦と横の全部の組 (x, y) の並び。move は、クロージャが y を自分の中へ移して持つ指定。
            .flat_map(|y| (0..4).map(move |x| (x, y)))
            // 各画素の被覆率。
            .map(|(x, y)| mask.get(x, y))
            .sum();
        assert!((total - 8.0).abs() < 1e-9);
    }

    #[test]
    fn 頂点が時計回りでも反時計回りでも同じマスクになる() {
        let clockwise = vec![(1.2, 1.7), (7.3, 2.1), (5.9, 6.4), (2.2, 5.5)];
        // clone は値の複製。反対向きにするために、別の Vec を作る。
        let mut counter = clockwise.clone();
        // reverse は、並びを逆にする（時計回りと反時計回りが入れ替わる）。
        counter.reverse();

        let a = coverage_mask(&clockwise, 12, 10).expect("作れる");
        let b = coverage_mask(&counter, 12, 10).expect("作れる");

        // Option<Bounds> どうしも == で比べられる（derive の PartialEq）。
        assert_eq!(a.bounds(), b.bounds());
        // 0 から 9 まで繰り返す。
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
        // rotate_left(n) は、先頭の n 個を最後へ回す。頂点の始まりをずらす。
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
        // 左に画像の外（x < 0）へはみ出し、右の端は小数（11.4）。外接は x が -5 から 12、y が 3 から 13。画像は 10 × 20。
        // 左は負の x（画像の外）。
        let polygon = vec![(-5.0, 3.0), (11.4, 3.0), (11.4, 13.0), (-5.0, 13.0)];

        let mask = coverage_mask(&polygon, 10, 20).expect("作れる");

        assert_eq!(
            mask.bounds(),
            // Some(Bounds { ... }) と比べる。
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
        // U の字。凹み（4..8 の幅、y が 0..6）の中は、多角形の外。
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
        // 画像（20 × 20）の外にある三角形。
        let polygon = vec![(30.0, 30.0), (40.0, 30.0), (40.0, 40.0)];

        let mask = coverage_mask(&polygon, 20, 20).expect("作れる");

        // 範囲が None。
        assert_eq!(mask.bounds(), None);
        assert_eq!(mask.get(0, 0), 0.0);
    }

    #[test]
    fn 不正な多角形は誤りになる() {
        // 一直線に並ぶ 3 点（面積 0）。
        let line = vec![(0.0, 0.0), (1.0, 1.0), (2.0, 2.0)];
        // 一直線の上を行って戻る 4 点（点は 4 つあるが、幅が 0）。
        // vec![...] は、点を並べた Vec。
        let back_and_forth = vec![(0.0, 0.0), (4.0, 4.0), (2.0, 2.0), (3.0, 3.0)];
        // (入力, 期待する誤り) の組の配列。1 つのテストで、全部の誤りを確かめる。
        let cases = [
            (vec![(0.0, 0.0), (1.0, 1.0)], RegionError::TooFewPoints),
            // vec![] は空の Vec。
            (vec![], RegionError::TooFewPoints),
            (
                // f64::NAN は「数でない値」。
                vec![(0.0, 0.0), (1.0, f64::NAN), (2.0, 0.0)],
                RegionError::NotFinite,
            ),
            (
                // f64::INFINITY は無限大。
                vec![(0.0, 0.0), (f64::INFINITY, 1.0), (2.0, 0.0)],
                RegionError::NotFinite,
            ),
            (
                // 2e9 は 2 × 10 の 9 乗。座標の上限（1e9）より大きい。
                vec![(0.0, 0.0), (2e9, 1.0), (2.0, 0.0)],
                RegionError::OutOfRange,
            ),
            (line, RegionError::ZeroArea),
            // 幅 0 の 4 点も、一直線として断る。
            (back_and_forth, RegionError::ZeroArea),
            // 小数で、丸め誤差のぶん一直線から外れる 3 点。許容差（1e-9）の内側なので、一直線とみなす。
            (
                // 小数の点。
                vec![(0.1, 0.3), (0.7, 2.1), (1.3, 3.9), (0.37, 1.11)],
                RegionError::ZeroArea,
            ),
            (
                vec![(1.0, 1.0), (1.0, 1.0), (1.0, 1.0)],
                RegionError::ZeroArea,
            ),
        ];

        // (a, b) の組を、その場で 2 つの変数に分けて受け取る。
        for (polygon, expected) in cases {
            assert_eq!(
                coverage_mask(&polygon, 10, 10),
                Err(expected),
                // {polygon:?} は、Debug の形で変数を埋める（落ちたときに、どの多角形かが分かる）。
                "{polygon:?}"
            );
        }
    }

    #[test]
    fn 面積が_0_でも一直線でなければ断らず両方の輪が塗られる() {
        // 左右が対称な 8 の字（符号つきの面積は 0）。左の輪は (0,0)-(4,4)-(0,8)、右の輪は (4,4)-(8,8)-(8,0)。
        // 8 の字の点（辺が真ん中で交わる）。
        let figure_eight = vec![(0.0, 0.0), (8.0, 8.0), (8.0, 0.0), (0.0, 8.0)];

        // 断られずに作れる。expect は、失敗ならテストを落とす。
        let mask = coverage_mask(&figure_eight, 10, 10).expect("作れる");

        // どちらの輪の中も、被覆率 1.0 で当たり。
        assert_eq!(mask.get(0, 3), 1.0);
        // 右の輪の中も 1.0。
        assert_eq!(mask.get(6, 3), 1.0);
        // && は「かつ」。どちらも当たり。
        assert!(is_hit(mask.get(0, 3)) && is_hit(mask.get(6, 3)));
        // 輪の外（上と下の三角の外）は 0。
        assert_eq!(mask.get(3, 0), 0.0);
        // 右下の隅も 0。
        assert_eq!(mask.get(9, 9), 0.0);
    }

    #[test]
    fn 大きさの違う_8_の字は小さい輪も大きい輪も塗られる() {
        // 小さい輪（0,0)-(8/3,8/3)-(0,4) と大きい輪 (8/3,8/3)-(8,8)-(8,0) は、符号つきの面積の向きが逆。小さい方が 0 にならないこと。
        let figure_eight = vec![(0.0, 0.0), (8.0, 8.0), (8.0, 0.0), (0.0, 4.0)];

        // 作る。
        let mask = coverage_mask(&figure_eight, 10, 10).expect("作れる");
        // 点の並びを逆にしたマスク（ブロックの最後の式が値になる）。
        let reversed = {
            // clone は複製。
            let mut points = figure_eight.clone();
            // reverse は、並びを逆にする。
            points.reverse();
            // 逆向きのマスク。
            coverage_mask(&points, 10, 10).expect("作れる")
        };

        // 小さい輪の中 (0, 2) も、大きい輪の中 (6, 3) も、被覆率 1.0。
        assert_eq!(mask.get(0, 2), 1.0);
        // 大きい輪の中も 1.0。
        assert_eq!(mask.get(6, 3), 1.0);
        // どちらも当たり。
        assert!(is_hit(mask.get(0, 2)) && is_hit(mask.get(6, 3)));
        // 向きを逆にしても同じ。
        assert_eq!(mask, reversed);
    }

    #[test]
    fn 座標が大きくても一直線なら断る() {
        // 小数の 5 点を 1e7 倍と 1e8 倍にする。丸め誤差で、外積は 0 ではなくなる（1e7 倍で約 0.016、1e8 倍で 2）。点から直線までの距離は、どちらも 1e-9 の相対の許容差の内側。座標は上限（1e9）の内側。
        // 倍率を 1 つずつ。
        for scale in [1.0, 1e3, 1e7, 1e8] {
            // 5 点の配列を、1 つずつ借りて（iter）、
            let line: Vec<(f64, f64)> = [(0.1, 0.3), (0.7, 2.1), (1.3, 3.9), (0.37, 1.11)]
                .iter()
                // x と y に倍率を掛け、
                .map(|point| (point.0 * scale, point.1 * scale))
                // Vec にまとめる。
                .collect();

            // 10×10 の画像に対して作る（画像の外でも、多角形の確かめは先にする）。
            let result = coverage_mask(&line, 10, 10);

            // 一直線なので ZeroArea。失敗したときは倍率を表示する。
            assert_eq!(result, Err(RegionError::ZeroArea), "{scale}");
        }
    }

    #[test]
    fn 一直線に近くても幅があれば断らない() {
        // 長さ 100 の底辺と、直線から 0.001 離れた点（距離が 1e-9 ×長さ 100 より大きい）。細い三角形だが、一直線ではない。
        // 細い三角形。
        let thin = vec![(0.0, 0.0), (100.0, 0.0), (50.0, 0.001)];
        // 座標が大きいときも同じ。長さ 1e8 の底辺と、直線から 1 離れた点（許容差 1e-9 × 1e8 = 0.1 より大きい）。
        // 1e8 は 10 の 8 乗。大きな三角形。
        let big = vec![(0.0, 0.0), (1e8, 0.0), (5e7, 1.0)];

        // 断られずに作れる。
        assert!(coverage_mask(&thin, 200, 10).is_ok());
        // 大きな三角形も、断られない。
        assert!(coverage_mask(&big, 10, 10).is_ok());
    }

    #[test]
    fn 面積が_0_のとげは断らず被覆率が全部_0_のマスクになる() {
        // 底辺 (0,0)-(4,0) から、(4,1) へ伸びて、(4,0) へ戻るとげ。点は一直線ではないが、囲む面積は 0（行きと帰りが打ち消し合う）。断らず、画像の中は全部 0 になる。断らない理由は、被覆が全部 0 になる入力は、逆向きに重なる図形のように、打ち消し合いの規則（向きが逆の重なりは 0）で正しく作れるものもあり、被覆が全部 0 であることだけでは誤りと決められないから（画像の外にある図形が、範囲なしになるのも同じ）。
        // とげの形の点。
        let spike = vec![(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (4.0, 0.0)];

        // 作れる（断られない）。
        let mask = coverage_mask(&spike, 10, 10).expect("作れる");

        // 画像の全部の画素を見る。
        for y in 0..10 {
            // 横も同じ。
            for x in 0..10 {
                // どの画素も被覆率 0。
                assert_eq!(mask.get(x, y), 0.0, "({x}, {y})");
            }
        }
    }

    #[test]
    fn 範囲が大きすぎるときは誤りになる() {
        // 100_000 の _ は、桁を読みやすくする区切り（値は変わらない）。大きな三角形。
        let polygon = vec![(0.0, 0.0), (100_000.0, 0.0), (100_000.0, 100_000.0)];

        // 画素の数が上限を超える。
        let result = coverage_mask(&polygon, 100_000, 100_000);

        assert_eq!(result, Err(RegionError::TooLarge));
    }

    #[test]
    fn 被覆率は画素を細かく分けて数えた割合と合う() {
        // 凹みがあり、画像の外（x < 0 と y > 12）にはみ出す形。1 画素を 64 × 64 に分けて、中に入る点の割合を数える。
        // 点を縦に並べた書き方（rustfmt が整えた形）。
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

        // 12_u32 は、型を u32 と決めた 12。mask.get が u32 を受け取るため。
        for y in 0..12_u32 {
            for x in 0..12_u32 {
                // 1 画素を 64 × 64 に分けて、中に入る点を数える。
                let count = (0..64)
                    .flat_map(|j| (0..64).map(move |i| (i, j)))
                    // |(i, j)| は、組をその場で分けて受け取るクロージャ。
                    .filter(|(i, j)| {
                        // f64::from は、整数を f64 に広げる（失敗しない変換）。*i は借りた値の中身。+ 0.5 で、小さな四角の真ん中の点にする。
                        let px = f64::from(x) + (f64::from(*i) + 0.5) / 64.0;
                        let py = f64::from(y) + (f64::from(*j) + 0.5) / 64.0;
                        inside(&polygon, px, py)
                    })
                    // count は、残った要素の数。
                    .count();
                // 中に入った点の割合。
                let expected = count as f64 / 4096.0;
                // 3 つめ以降は、落ちたときに出す説明。{x} は変数 x を埋める。
                assert!((mask.get(x, y) - expected).abs() < 0.01, "({x}, {y})");
                // 全部外なら厳密に 0、全部中なら厳密に 1（足し算の丸め誤差を残さない）。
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

        // Mask どうしを == で比べる（derive の PartialEq）。
        assert_eq!(a, b);
    }

    #[test]
    fn ぼかしの半径の外は厳密に0になり範囲はその大きさになる() {
        // σ = 2 の半径は ceil(6) = 6。四角（2..12, 3..13）を 6 広げた範囲が、値を持つ範囲。
        let mask = region_mask(&square(), 2.0, 30, 30).expect("作れる");

        assert_eq!(
            mask.bounds(),
            Some(Bounds {
                height: 19,
                width: 18,
                x: 0,
                y: 0
            })
        );
        assert!(mask.get(17, 8) > 0.0);
        assert_eq!(mask.get(18, 8), 0.0);
        assert_eq!(mask.get(8, 19), 0.0);
        // 真ん中は、辺から 5 画素（2.5σ）離れていて、1 次元では 2Φ(2.5)-1 ≒ 0.988、縦横で掛けて約 0.975。
        assert!((mask.get(7, 8) - 0.975).abs() < 0.005);
    }

    #[test]
    fn ぼかしの半径の外は画像の中のどの位置でも厳密に0になる() {
        // 多角形が画像の真ん中にあるとき。四角（10..20）を、σ = 1.5（半径 5）で、5 広げた 5..25 の外は 0。
        let polygon = vec![(10.0, 10.0), (20.0, 10.0), (20.0, 20.0), (10.0, 20.0)];

        let mask = region_mask(&polygon, 1.5, 40, 40).expect("作れる");

        for y in 0..40 {
            for x in 0..40 {
                // (5..25) は 5 から 24 までの範囲。四角（10..20）を半径 5 だけ広げた範囲の外。
                if !(5..25).contains(&x) || !(5..25).contains(&y) {
                    assert_eq!(mask.get(x, y), 0.0, "({x}, {y})");
                }
            }
        }
        assert!(mask.get(5, 15) > 0.0);
        assert!(mask.get(24, 15) > 0.0);
    }

    #[test]
    fn シグマが0ならぼかさず多角形の範囲だけになる() {
        let mask = region_mask(&square(), 0.0, 20, 20).expect("作れる");

        assert_eq!(
            mask.bounds(),
            Some(Bounds {
                height: 10,
                width: 10,
                x: 2,
                y: 3
            })
        );
        assert_eq!(mask.get(1, 8), 0.0);
        assert_eq!(mask.get(2, 8), 1.0);
    }

    #[test]
    fn ぼかしても被覆率の合計は変わらない() {
        // 画像の端から 6 画素（半径）以上離して置く。端に近いと、画像の外に出た分が数えられない。
        // 四角を、右と下へ 10 ずらす。
        let inner: Vec<(f64, f64)> = square().iter().map(|p| (p.0 + 10.0, p.1 + 10.0)).collect();
        let sharp = region_mask(&inner, 0.0, 40, 40).expect("作れる");
        let soft = region_mask(&inner, 2.0, 40, 40).expect("作れる");
        // 引数と戻り値の型を書いたクロージャ。画像全体の値を足す。
        let sum = |mask: &Mask| -> f64 {
            (0..40)
                .flat_map(|y| (0..40).map(move |x| (x, y)))
                .map(|(x, y)| mask.get(x, y))
                .sum()
        };

        assert!((sum(&sharp) - 100.0).abs() < 1e-9);
        assert!((sum(&soft) - 100.0).abs() < 1e-9);
    }

    #[test]
    fn 画像の外にはみ出した部分もぼかしの計算に使う() {
        // 多角形が画像の左（x < 0）に大きくはみ出している。画像の左端の画素は、ぼかしても 1 に近いまま。
        let polygon = vec![(-50.0, 2.0), (6.0, 2.0), (6.0, 18.0), (-50.0, 18.0)];

        let mask = region_mask(&polygon, 2.0, 20, 20).expect("作れる");

        assert!(mask.get(0, 10) > 0.99);
        assert!(mask.get(6, 10) > 0.4 && mask.get(6, 10) < 0.6);
    }

    #[test]
    fn 範囲は多角形の外接の範囲をぼかしの半径だけ広げて画像の中に切ったものになる() {
        // 外接は x 2..12、y 3..13。σ = 1 の半径は 3。画像は 14 × 20 なので、右は 14 で切れる。
        let bounds = region_bounds(&square(), 1.0, 14, 20).expect("決められる");

        assert_eq!(
            bounds,
            Some(Bounds {
                height: 16,
                width: 14,
                x: 0,
                y: 0
            })
        );
        let mask = region_mask(&square(), 1.0, 14, 20).expect("作れる");
        assert_eq!(mask.bounds(), bounds);
    }

    #[test]
    fn 不正なぼかしの値は誤りになる() {
        // [...] の配列を for で 1 つずつ。負、NaN、無限大、上限より大きい値は、全部断られる。
        for feather in [-1.0, f64::NAN, f64::INFINITY, MAX_FEATHER + 1.0] {
            let result = region_mask(&square(), feather, 20, 20);

            assert_eq!(result, Err(RegionError::InvalidFeather), "{feather}");
        }
    }

    #[test]
    fn ぼかしがあっても頂点が時計回りでも反時計回りでも同じマスクになる() {
        let clockwise = vec![(1.2, 1.7), (7.3, 2.1), (5.9, 6.4), (2.2, 5.5)];
        let mut counter = clockwise.clone();
        counter.reverse();

        let a = region_mask(&clockwise, 1.5, 12, 10).expect("作れる");
        let b = region_mask(&counter, 1.5, 12, 10).expect("作れる");

        assert_eq!(a.bounds(), b.bounds());
        for y in 0..10 {
            for x in 0..12 {
                assert!((a.get(x, y) - b.get(x, y)).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn 画像の外のぼかしの届く多角形は範囲を持つが遠い多角形は範囲なしになる() {
        // 画像は 20 × 20。多角形は x が 22 から 30 で、画像の右の外。σ = 1（半径 3）なら 19 まで届く。σ = 0 なら届かない。
        let polygon = vec![(22.0, 5.0), (30.0, 5.0), (30.0, 10.0), (22.0, 10.0)];

        // region_bounds は、マスクを作らずに、値を持つ範囲だけ返す。
        let reach = region_bounds(&polygon, 1.0, 20, 20).expect("決められる");
        let far = region_bounds(&polygon, 0.0, 20, 20).expect("決められる");

        assert_eq!(
            reach,
            Some(Bounds {
                height: 11,
                width: 1,
                x: 19,
                y: 2
            })
        );
        // ぼかさなければ、画像の外の多角形は、画像の中に値のある画素を持たない。
        assert_eq!(far, None);
    }

    #[test]
    fn ぼかしても値は1を超えない() {
        // 画像いっぱいの四角。ぼかしの重みの合計は 1 だが、小数の足し算の誤差で 1 をわずかに超えることがある。超えた値は 1 に収める。
        let polygon = vec![(-20.0, -20.0), (60.0, -20.0), (60.0, 60.0), (-20.0, 60.0)];

        // いくつかの σ を試す。
        for feather in [0.7, 1.3, 2.9, 3.1, 4.7] {
            let mask = region_mask(&polygon, feather, 40, 40).expect("作れる");

            for y in 0..40 {
                for x in 0..40 {
                    // どの画素も 1 を超えない。
                    assert!(mask.get(x, y) <= 1.0, "σ = {feather}, ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn ぼかしの外側を数える範囲が大きすぎるときも誤りになる() {
        // 画像は 5792 × 5792（約 3355 万画素で、上限の 2 の 25 乗 = 33,554,432 以下）。σ = 1000（半径 3000）で、被覆率を数える範囲は 11792 × 11792 になり、上限を超える。
        let polygon = vec![(-5000.0, -5000.0), (9000.0, -5000.0), (9000.0, 9000.0)];

        // 被覆率を数える範囲が上限を超えるので、メモリを確保する前に断られる。
        let result = region_mask(&polygon, 1000.0, 5792, 5792);

        assert_eq!(result, Err(RegionError::TooLarge));
    }

    #[test]
    // (x, y, 幅, 高さ, 期待するタイルの数) の組を並べて、1 つずつ確かめる。
    fn タイルの数は範囲が触れる256四方の格子の数になる() {
        let cases = [
            (0, 0, 1, 1, 1),
            (0, 0, 256, 256, 1),
            (0, 0, 257, 256, 2),
            (255, 255, 2, 2, 4),
            (256, 0, 256, 1, 1),
            (100, 100, 700, 10, 4),
        ];

        // for の ( ) は、組を分けて受け取る。
        for (x, y, width, height, expected) in cases {
            let bounds = Bounds {
                height,
                width,
                x,
                y,
            };

            // 最後の引数は、失敗したときに出す文。{bounds:?} は、値をデバッグ用の形で入れる。
            assert_eq!(tile_count(bounds), expected, "{bounds:?}");
        }
    }

    #[test]
    fn 幅か高さが_0_の範囲でも落ちずタイルは_0_個になる() {
        // Bounds は pub のフィールドで、0 の幅や高さも作れる。0 - 1 の引き算で落ちない。
        // 幅が 0 の範囲。
        let zero_width = Bounds {
            height: 5,
            width: 0,
            x: 10,
            y: 10,
        };
        // 高さが 0 の範囲。
        let zero_height = Bounds {
            height: 0,
            width: 5,
            x: 10,
            y: 10,
        };
        // 幅も高さも 0 の範囲。
        let empty = Bounds {
            height: 0,
            width: 0,
            x: 0,
            y: 0,
        };

        // 落ちずに 0 個。
        assert_eq!(tile_count(zero_width), 0);
        // 高さが 0 でも 0 個。
        assert_eq!(tile_count(zero_height), 0);
        // 両方 0 でも 0 個。
        assert_eq!(tile_count(empty), 0);
    }

    #[test]
    fn u32_の端までの範囲でもあふれず正しい数になる() {
        // x が u32 の最大のあたりで、幅も大きい（u32 の足し算なら start + len があふれる）。x は 4_294_967_295 - 99、幅 100 なら、最後の画素が u32 の最大で、触れるタイルは 1 つ。
        // x が u32 の最大のあたり。
        let edge = Bounds {
            height: 1,
            width: 100,
            x: u32::MAX - 99,
            y: 0,
        };
        // 幅が u32 の最大の範囲。
        let wide = Bounds {
            height: 1,
            width: u32::MAX,
            x: 0,
            y: 0,
        };

        // u32 のままなら足し算があふれる範囲でも、1 つ。
        assert_eq!(tile_count(edge), 1);
        // 幅 u32::MAX は、2^32 - 1 画素。256 で割ると 2^24 タイル（最後の 1 画素が 2^24 番目の手前）。
        // 1 << 24 は 2 の 24 乗（16,777,216）。
        assert_eq!(tile_count(wide), 1 << 24);
    }

    #[test]
    fn 極小の_feather_は_nan_にならずぼかさないのと同じになる() {
        let polygon = vec![(2.5, 1.5), (9.0, 1.5), (9.0, 7.25), (2.5, 7.25)];
        let sharp = region_mask(&polygon, 0.0, 12, 10).expect("作れる");

        // 1e-200 は 2σ² が 0 に潰れる。1e-160 などは潰れず、半径 1 でも端の重みが 0 になる。どちらも値はぼかさないのと同じ。
        for feather in [1e-200, 1e-160, 1e-154, f64::MIN_POSITIVE] {
            let mask = region_mask(&polygon, feather, 12, 10).expect("作れる");

            for y in 0..10 {
                for x in 0..12 {
                    let value = mask.get(x, y);
                    assert!(value.is_finite(), "{feather} ({x}, {y})");
                    assert_eq!(value, sharp.get(x, y), "{feather} ({x}, {y})");
                }
            }
        }
        // 潰れる feather は、範囲（bbox）も、ぼかさないのと同じ（半径 0）。
        assert_eq!(
            region_bounds(&polygon, 1e-200, 12, 10),
            region_bounds(&polygon, 0.0, 12, 10)
        );
    }

    #[test]
    fn 半径が_0_ならぼかしの計算をせず被覆率をそのまま返す() {
        // 半径 0 の段取り。被覆率を数える範囲（cover）と値を持つ範囲（out）は、plan_rect が作るのと同じく、同じ範囲（2×2 画素）。
        // 2×2 画素の範囲（横 0〜2・縦 0〜2）。
        let range = Rect {
            x0: 0,
            x1: 2,
            y0: 0,
            y1: 2,
        };
        // 手で作った段取り。
        let plan = Plan {
            // 被覆率を数える範囲。Rect は Copy なので、同じ値を 2 か所に使える。
            cover: range,
            // 値を持つ範囲（cover と同じ）。
            out: range,
            // ぼかしの半径は 0。
            radius: 0,
        };
        // 重み [1.0] のぼかしは、値を変えない。ぼかしの計算（blur）が変えるのは、最後の clamp（0 から 1 に収める）だけ。ふつうの被覆率は 0 から 1 に収まっているので、近道を通ったかを見分けられない。見分けるために、範囲の外の値（-0.5 と 1.5）を入れる。近道なら、そのまま返る。ぼかしの計算を通れば、0.0 と 1.0 に収まる。
        // 範囲の外の値を含む 2×2 の被覆率。
        let coverage = vec![-0.5, 0.25, 1.5, 1.0];

        // ぼかす。clone は複製（あとで比べるために残す）。
        let values = smooth(coverage.clone(), &plan, 0.0);

        // 近道を通れば、そのまま。ぼかしの計算を通ると、-0.5 は 0.0、1.5 は 1.0 になって、違ってしまう。
        assert_eq!(values, coverage);
    }

    #[test]
    fn 半径が_0_の段取りは被覆率の範囲と値の範囲が同じになる() {
        // 上のテストが前提にしている形を、plan が実際にそう作ることで確かめる。斜めの辺のある四角形を、画像の中に置き、feather 0 で段取りを作る。
        // 斜めの辺のある四角形。
        let polygon = vec![(1.3, 1.1), (9.7, 2.2), (8.1, 8.8), (2.4, 7.5)];

        // 変数 plan と関数 plan は同じ名前（( ) を付けた呼び出しが関数）。12×12 の画像で、feather 0 の段取りを作る。
        let plan = plan(&polygon, 0.0, 12, 12)
            // Result の成功を取り出す。
            .expect("作れる")
            // Option の Some を取り出す（画像の中に値のある画素がある）。
            .expect("範囲がある");

        // Rect は PartialEq を持たないので、4 つの端を組にして比べる。
        // edges は、範囲の 4 つの端を組にして返すクロージャ。
        let edges = |rect: Rect| (rect.x0, rect.x1, rect.y0, rect.y1);
        // 半径は 0。
        assert_eq!(plan.radius, 0);
        // 被覆率の範囲と値の範囲は、同じ。
        assert_eq!(edges(plan.cover), edges(plan.out));
    }

    #[test]
    fn feather_が_0_のマスクは被覆率だけのマスクと同じになる() {
        // 斜めの辺のある四角形。
        let polygon = vec![(1.3, 1.1), (9.7, 2.2), (8.1, 8.8), (2.4, 7.5)];

        // feather 0 のマスク（半径 0）。
        let feathered = region_mask(&polygon, 0.0, 12, 12).expect("作れる");
        // ぼかしを持たない、被覆率だけのマスク。
        let plain = coverage_mask(&polygon, 12, 12).expect("作れる");

        // Mask どうしを == で比べる。同じ。
        assert_eq!(feathered, plain);
    }

    #[test]
    fn 四角の重なりは重ならなければ_none_になる() {
        let a = Bounds {
            height: 4,
            width: 6,
            x: 2,
            y: 3,
        };
        let side = Bounds {
            height: 4,
            width: 3,
            x: 5,
            y: 1,
        };
        let apart = Bounds {
            height: 2,
            width: 2,
            x: 8,
            y: 3,
        };
        let touching = Bounds {
            height: 4,
            width: 2,
            x: 8,
            y: 3,
        };

        assert_eq!(
            a.overlap(side),
            Some(Bounds {
                height: 2,
                width: 3,
                x: 5,
                y: 3
            })
        );
        assert_eq!(a.overlap(apart), None);
        // 辺が接するだけ（重なる画素が無い）なら None。
        assert_eq!(a.overlap(touching), None);
    }

    #[test]
    fn マスクの積は重なりの中だけ値を掛けて外は0にする() {
        // 左の辺が x = 4.5 の四角（画素 4 は 0.5）と、一様な 1 の四角を掛ける。
        let half = vec![(4.5, 0.0), (10.0, 0.0), (10.0, 6.0), (4.5, 6.0)];
        let a = coverage_mask(&half, 12, 8).expect("作れる");
        let b = coverage_mask(&[(6.0, 2.0), (12.0, 2.0), (12.0, 8.0), (6.0, 8.0)], 12, 8)
            .expect("作れる");

        let product = a.product(&b);

        assert_eq!(
            product.bounds(),
            a.bounds()
                .and_then(|a| a.overlap(b.bounds().expect("ある")))
        );
        assert_eq!(product.get(6, 2), 1.0);
        assert_eq!(product.get(5, 2), 0.0);
        assert_eq!(product.get(10, 2), 0.0);
        // 0.5 と 1 の積。
        assert_eq!(a.product(&a).get(4, 1), 0.25);
    }

    #[test]
    fn 重ならないマスクの積は空になる() {
        let a = coverage_mask(&[(0.0, 0.0), (3.0, 0.0), (3.0, 3.0), (0.0, 3.0)], 12, 8)
            .expect("作れる");
        let b = coverage_mask(&[(6.0, 4.0), (9.0, 4.0), (9.0, 7.0), (6.0, 7.0)], 12, 8)
            .expect("作れる");

        assert_eq!(a.product(&b), Mask::default());
        assert_eq!(a.product(&Mask::default()).bounds(), None);
    }
}
