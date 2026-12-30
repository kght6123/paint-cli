// paint view の計算（DESIGN §5・§6）。キャンバスの一部（bbox）を切り出して、指定の倍率で拡大・縮小した画像を作る。
// ここは計算だけ。ファイルへの保存や JSON は paint-infra と paint-cli が受け持つ。

use crate::color::{clamp_to_read, linear_table, linear_to_srgb};
use crate::image::{Image, ImageError, MAX_BYTES};
use std::collections::BTreeMap;
// Range は、a..b の型（始まりと終わりの手前）。
use std::ops::Range;

// 出力の長い辺の既定値（px）。AI に見せる画像の大きさの目安。
pub const DEFAULT_MAX_SIDE: u32 = 1092;
// --max-side に許す上限。8192 × 8192 × 4 バイトは 256 MiB で、画像の大きさの上限（MAX_BYTES）に収まる。
pub const MAX_SIDE_LIMIT: u32 = 8192;

// Lanczos の窓の広さ（片側 3 画素）。この外の画素は混ぜない。
const LANCZOS_REACH: f64 = 3.0;

// 横に混ぜた 1 列ぶんの値の数。混ぜた値（赤・緑・青・透明度の 4 つ）、読んだ画素の最小の 4 つ、最大の 4 つの順に並べる。
const COLUMN_VALUES: usize = 12;

// 切り出す範囲。x, y は左上、w, h は幅と高さ（キャンバスの画素の単位）。
// Copy は、代入しても元の値がそのまま使える（コピーされる）印。小さい値の型に付ける。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bbox {
    pub h: u32,
    pub w: u32,
    pub x: u32,
    pub y: u32,
}

// Display を実装すると、{} で文字にできる。bbox は、--bbox に書く形の x,y,幅,高さ にする。
impl std::fmt::Display for Bbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{},{},{},{}", self.x, self.y, self.w, self.h)
    }
}

// 倍率の計算が決めた、出力の大きさと実際の倍率。src は余白を足したあとの切り出し範囲（左上が origin）。
// scale_x, scale_y は、出力を整数 px に丸めたあとの実際の倍率（出力の幅 ÷ 切り出しの幅）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewPlan {
    pub out_h: u32,
    pub out_w: u32,
    pub scale_x: f64,
    pub scale_y: f64,
    pub src: Bbox,
}

// 拡大・縮小のやり方。Nearest は一番近い画素をそのまま写す。Lanczos は周りの画素を重みをつけて混ぜる（滑らかになる）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sampling {
    Lanczos,
    Nearest,
}

// view を作れなかった理由。どれも、頼み方が悪い（入力の誤り）ことを表す。
#[derive(Debug, Eq, PartialEq)]
pub enum ViewError {
    EmptyBbox,
    Image(ImageError),
    InvalidMaxSide,
    InvalidScale,
    OutsideImage,
}

// 1 つの軸（横か縦）で、出力の 1 画素が、元のどの画素をどんな重みで混ぜるか。(元の番号, 重み) の並び。
type Taps = Vec<Vec<(usize, f32)>>;

impl Sampling {
    /// 引数や記録に使う名前から、拡大・縮小のやり方を選ぶ。知らない名前なら None。
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "lanczos" => Some(Self::Lanczos),
            "nearest" => Some(Self::Nearest),
            _ => None,
        }
    }

    /// 引数や記録に使う名前。from_name の逆。
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Lanczos => "lanczos",
            Self::Nearest => "nearest",
        }
    }
}

impl ViewPlan {
    /// 出力画像の座標（viewport）を、キャンバスの座標にする。canvas = origin + viewport / scale。
    #[must_use]
    pub fn viewport_to_canvas(&self, viewport_x: f64, viewport_y: f64) -> (f64, f64) {
        (
            f64::from(self.src.x) + viewport_x / self.scale_x,
            f64::from(self.src.y) + viewport_y / self.scale_y,
        )
    }

    /// キャンバスの座標を、出力画像の座標にする。viewport_to_canvas の逆。
    #[must_use]
    pub fn canvas_to_viewport(&self, canvas_x: f64, canvas_y: f64) -> (f64, f64) {
        (
            (canvas_x - f64::from(self.src.x)) * self.scale_x,
            (canvas_y - f64::from(self.src.y)) * self.scale_y,
        )
    }
}

/// bbox の4辺に pad を足して、画像の中に切り詰める。
/// # Errors
/// bbox の幅か高さが 0 のとき、bbox の左上が画像の外のとき、またはどちらかが画像の外に完全に出るとき。
pub fn padded_bbox(bbox: Bbox, pad: u32, width: u32, height: u32) -> Result<Bbox, ViewError> {
    if bbox.w == 0 || bbox.h == 0 {
        return Err(ViewError::EmptyBbox);
    }
    // 横と縦を同じ関数で計算する。? は、Err ならここで関数を抜ける。
    let (x, w) = pad_axis(bbox.x, bbox.w, pad, width)?;
    let (y, h) = pad_axis(bbox.y, bbox.h, pad, height)?;
    Ok(Bbox { h, w, x, y })
}

/// bbox が画像の右か下にはみ出すとき、画像の中に切り詰めた bbox を返す。はみ出さなければ None。余白は足さない。
/// bbox の左上が画像の中にあることを前提にする（`padded_bbox` が通ったあとに呼ぶ）。
#[must_use]
pub fn clipped_bbox(bbox: Bbox, width: u32, height: u32) -> Option<Bbox> {
    let clipped = Bbox {
        h: bbox.h.min(height.saturating_sub(bbox.y)),
        w: bbox.w.min(width.saturating_sub(bbox.x)),
        x: bbox.x,
        y: bbox.y,
    };

    // bool の then_some は、true なら Some(値)、false なら None にする。
    (clipped != bbox).then_some(clipped)
}

/// 切り出す範囲から、出力の大きさと実際の倍率を決める。
/// 倍率は scale と「長い辺が max_side に収まる倍率」の小さい方。出力の幅と高さは四捨五入して整数にし（最小 1）、scale_x と scale_y は丸めたあとの値で計算し直す。
/// # Errors
/// 切り出す範囲の幅か高さが 0 のとき、scale が 0 以下か有限でないとき、max_side が 0 か `MAX_SIDE_LIMIT` を超えるとき。
pub fn plan_view(src: Bbox, scale: f64, max_side: u32) -> Result<ViewPlan, ViewError> {
    // 幅か高さが 0 の範囲は、ここで断る（padded_bbox を通らずに呼ばれても、0 で割らない）。
    if src.w == 0 || src.h == 0 {
        return Err(ViewError::EmptyBbox);
    }
    // is_finite は、無限大でも NaN（数でない値）でもないこと。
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

/// 切り出した範囲を、plan の大きさの画像にする。範囲の外の画素は見ない（端の画素を延ばして使う）。
/// 色は透明度で重みづけして（premultiplied）、線形の値で混ぜる。透明な画素の色が、隣の色に混ざらないようにするため。
/// # Errors
/// 切り出す範囲が画像からはみ出しているとき、出力の大きさが 0 のとき、画素列が上限（`MAX_BYTES`）を超えるとき（手で作った plan だけ。plan_view が作ったものは、max_side で収まっている）。画素を確保する前に断る。
pub fn resample(src: &Image, plan: &ViewPlan, sampling: Sampling) -> Result<Image, ViewError> {
    let pixels = sample_pixels(src, plan, sampling)?;
    // map_err は、エラーの型を変える。ImageError を ViewError::Image に包む（ViewError::Image は関数として呼べる）。
    Image::new(plan.out_w, plan.out_h, pixels).map_err(ViewError::Image)
}

// 切り出した範囲を plan の大きさに Lanczos で拡大・縮小したときの出力のうち、window（出力の左上が原点の長方形）の分だけを作る。window の画素は、`resample` で全体を作ってから window を切り出したものと完全に同じ（重みも足し方も同じ計算）。window の分の画素しか確保しないので、plan の出力が巨大でも、window が小さければ軽い。
// # Errors
// `resample` と同じ。さらに、window が空のとき（Empty）と、出力からはみ出すとき（OutsideImage）。
pub fn resample_window(src: &Image, plan: &ViewPlan, window: Bbox) -> Result<Image, ViewError> {
    // 確かめて、窓の分の画素列を作る。? は、失敗ならその誤りで関数を終える。
    let pixels = window_pixels(src, plan, window, false)?;

    // 窓の大きさの画像にする。map_err は、誤りの型を ViewError に包み替える。最後の式なので戻り値。
    Image::new(window.w, window.h, pixels).map_err(ViewError::Image)
}

/// `resample_window` と同じ窓の分の画素を、読んだ画素の最小〜最大（R・G・B・A ごと、線形・premultiplied）に収めて作る。Lanczos は、くっきりした境目で行きすぎるので、元の絵にない濃い色や明るい色が出ない。読んだ画素は、出力の 1 画素が混ぜる、横と縦の全部の画素。`patch --from external` が使う（`view` は収めない）。
/// # Errors
/// `resample_window` と同じ。
pub fn resample_window_bounded(
    src: &Image,
    plan: &ViewPlan,
    window: Bbox,
) -> Result<Image, ViewError> {
    // 確かめて、収めた窓の分の画素列を作る。
    let pixels = window_pixels(src, plan, window, true)?;

    Image::new(window.w, window.h, pixels).map_err(ViewError::Image)
}

// 確かめてから（切り出す範囲・出力の大きさ・窓）、窓の分の画素列を作る。確かめるのは実行の文なので、let の並びとは別の関数に分ける。bounded が true なら、読んだ画素の最小〜最大に収める。
fn window_pixels(
    src: &Image,
    plan: &ViewPlan,
    window: Bbox,
    bounded: bool,
) -> Result<Vec<u8>, ViewError> {
    // 切り出す範囲が画像の中か。
    ensure_inside(src, plan)?;
    // 出力の大きさが作れる大きさか。
    ensure_output(plan)?;
    // 窓が空でなく、出力の中か。
    ensure_window(plan, window)?;

    // 確かめ終えたので、画素列を作って成功として返す。
    Ok(lanczos_pixels(src, plan, window, bounded))
}

// 出力の全体を表す window。
fn full_window(plan: &ViewPlan) -> Bbox {
    Bbox {
        h: plan.out_h,
        w: plan.out_w,
        x: 0,
        y: 0,
    }
}

// window が、空でなく、出力（plan.out_w × plan.out_h）の中に収まっているか。収まっていなければエラーにする。
fn ensure_window(plan: &ViewPlan, window: Bbox) -> Result<(), ViewError> {
    // 幅か高さが 0 の窓は空。
    if window.w == 0 || window.h == 0 {
        // 空の誤りで終える。
        return Err(ViewError::Image(ImageError::Empty));
    }
    // u64 に広げてから足す（u32 の足し算があふれないように）。窓の右端。
    let right = u64::from(window.x) + u64::from(window.w);
    // 窓の下端。
    let bottom = u64::from(window.y) + u64::from(window.h);
    // 右か下が出力からはみ出していれば、
    if right > u64::from(plan.out_w) || bottom > u64::from(plan.out_h) {
        // 範囲の外の誤りで終える。
        return Err(ViewError::OutsideImage);
    }
    // 確かめて問題が無かった（値は無いので ()）。
    Ok(())
}

// 出力の 1 画素が混ぜる、横か縦の元の画素と重み。窓は sin を使う Lanczos（a=3）。縮小のときは窓を広げて、間引きで細かい模様がちらつかないようにする。
// 窓が元の画像の外に出る分は、端の画素に足す。重みの合計は 1 にそろえる。
// range は、作る出力の番号の範囲（全体なら 0..out_len）。出力の 1 画素の重みは、その画素の番号だけで決まるので、範囲の分だけ作っても、全体を作ったときと同じ値になる。
fn lanczos_taps(src_len: u32, out_len: u32, range: Range<u32>) -> Taps {
    let ratio = f64::from(src_len) / f64::from(out_len);
    let stretch = ratio.max(1.0);
    let reach = LANCZOS_REACH * stretch;
    let last = i64::from(src_len) - 1;
    // range は、番号の範囲（a..b）。map で 1 つずつ変えて、collect で Vec にまとめる。
    range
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
            let nearest = (center.floor() as i64).clamp(0, last) as usize;
            normalize(raw, nearest)
        })
        .collect()
}

// 重みの合計を 1 にそろえる。合計が 0 に近くて割れないときは、一番近い画素（nearest）だけを重み 1 にする。
fn normalize(raw: Vec<(usize, f64)>, nearest: usize) -> Vec<(usize, f32)> {
    let total: f64 = raw.iter().map(|tap| tap.1).sum();
    if total.abs() < 1e-9 {
        return vec![(nearest, 1.0)];
    }
    raw.into_iter()
        .map(|(at, weight)| (at, (weight / total) as f32))
        .collect()
}

// Lanczos の重み。x=0 で 1。それ以外は sinc(x) × sinc(x/3)。呼ぶ側が |x| ≤ 3 の範囲だけを渡す。
fn lanczos(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    let pi_x = std::f64::consts::PI * x;
    LANCZOS_REACH * libm::sin(pi_x) * libm::sin(pi_x / LANCZOS_REACH) / (pi_x * pi_x)
}

// 横に混ぜる。table は、0〜255 の線形の値の表（lanczos_pixels が 1 回だけ作って、行ごとに使い回す）。切り出した範囲の 1 行（row 行目）から、出力の幅の分だけ、線形・premultiplied の 4 値（赤・緑・青・透明度）を作って並べる。続けて、混ぜた画素の最小の 4 値と最大の 4 値も並べる（1 列 COLUMN_VALUES 個）。
fn horizontal_row(
    src: &Image,
    plan: &ViewPlan,
    cols: &Taps,
    table: &[f32; 256],
    row: usize,
) -> Vec<f32> {
    let width = src.width() as usize;
    let start = ((plan.src.y as usize + row) * width + plan.src.x as usize) * 4;
    let line = &src.pixels()[start..];
    let mut mixed = Vec::with_capacity(cols.len() * COLUMN_VALUES);
    for taps in cols {
        let mut sum = [0.0_f32; 4];
        let mut low = [f32::INFINITY; 4];
        let mut high = [f32::NEG_INFINITY; 4];
        for &(at, weight) in taps {
            let pixel = &line[at * 4..at * 4 + 4];
            let alpha = f32::from(pixel[3]) / 255.0;
            sum[0] += weight * alpha * table[usize::from(pixel[0])];
            sum[1] += weight * alpha * table[usize::from(pixel[1])];
            sum[2] += weight * alpha * table[usize::from(pixel[2])];
            sum[3] += weight * alpha;
            // 混ぜる前の、この画素の線形・premultiplied の 4 値。最小と最大に入れる。
            let value = [
                alpha * table[usize::from(pixel[0])],
                alpha * table[usize::from(pixel[1])],
                alpha * table[usize::from(pixel[2])],
                alpha,
            ];
            low = [0, 1, 2, 3].map(|c| low[c].min(value[c]));
            high = [0, 1, 2, 3].map(|c| high[c].max(value[c]));
        }
        mixed.extend(sum);
        mixed.extend(low);
        mixed.extend(high);
    }
    mixed
}

// 線形・premultiplied の 4 値から、sRGB の 8 ビットの画素 (r, g, b, a) に戻す。はみ出した値は 0.0〜1.0 に収め、透明度で割って straight に戻す。
fn encode(pixel: &[f32]) -> [u8; 4] {
    let alpha = pixel[3].clamp(0.0, 1.0);
    // 色を割るのは、丸める前の alpha（0.0〜1.0）。丸めたあとの alpha8 で割ると、透明度が低いほど色がずれる。
    let alpha8 = (alpha * 255.0).round() as u8;
    // 透明度が 0 の画素は、色に意味が無いので 0 にそろえる。
    if alpha8 == 0 {
        return [0, 0, 0, 0];
    }
    let color = |value: f32| linear_to_srgb((value / alpha).clamp(0.0, 1.0));
    [color(pixel[0]), color(pixel[1]), color(pixel[2]), alpha8]
}

// 切り出した範囲が画像の中に収まっているか。収まっていなければエラーにする。範囲の幅か高さが 0 の plan（手で作ったもの）も断る（0 で割らないため）。出力の大きさは、次の ensure_output が確かめる。
fn ensure_inside(src: &Image, plan: &ViewPlan) -> Result<(), ViewError> {
    let area = plan.src;
    if area.w == 0 || area.h == 0 {
        return Err(ViewError::EmptyBbox);
    }
    let right = u64::from(area.x) + u64::from(area.w);
    let bottom = u64::from(area.y) + u64::from(area.h);
    if right > u64::from(src.width()) || bottom > u64::from(src.height()) {
        return Err(ViewError::OutsideImage);
    }
    Ok(())
}

// 出力の大きさ（out_w × out_h × 4 バイト）が、画像として作れるかを、画素列を確保する前に確かめる。0 なら Empty、数えられないほど大きければ TooLarge（byte_len）、上限（MAX_BYTES）を超えても TooLarge。plan_view が作った plan は収まるが、手で作った plan は、何十 GB もの確保で落ちないよう、ここで断る。
fn ensure_output(plan: &ViewPlan) -> Result<(), ViewError> {
    let bytes = Image::byte_len(plan.out_w, plan.out_h).map_err(ViewError::Image)?;
    if bytes > MAX_BYTES {
        return Err(ViewError::Image(ImageError::TooLarge));
    }
    Ok(())
}

// Lanczos で混ぜる。出力の行ごとに、必要な元の行だけを横に混ぜ（cache に覚える）、縦に混ぜて、すぐ sRGB の 8 ビットにする。
// 出力の行が進むと、使う元の行も先へ進むので、もう使わない行は cache から捨てる。メモリに持つのは、窓の幅の分の行（縮小で約 6 × 倍率 + 1 行）だけ。
// window は、出力のうち作る長方形（出力の左上が原点）。全体なら (0, 0, out_w, out_h)。bounded が true なら、混ぜた値を、読んだ画素の最小〜最大に収める。窓の分の行と列だけ重みを作り、窓の分だけ画素を確保する。
fn lanczos_pixels(src: &Image, plan: &ViewPlan, window: Bbox, bounded: bool) -> Vec<u8> {
    // x..y は、x から y の手前までの範囲。窓の列の分だけ、重みを作る。
    let cols = lanczos_taps(plan.src.w, plan.out_w, window.x..window.x + window.w);
    // 窓の行の分だけ、重みを作る。
    let rows = lanczos_taps(plan.src.h, plan.out_h, window.y..window.y + window.h);
    // 線形の表は、ここで 1 回だけ作る（行ごとに作ると、256 回の powf を毎回やり直す）。
    let table = linear_table();
    let mut cache: BTreeMap<usize, Vec<f32>> = BTreeMap::new();
    // with_capacity は、あらかじめ窓の分の大きさ（幅×高さ×4）を確保する。as usize は、数の型の変換。
    let mut pixels = Vec::with_capacity(window.w as usize * window.h as usize * 4);
    for taps in &rows {
        // taps の先頭が一番小さい行番号（端で重なった分は同じ番号）。それより前の行は、もう使わない。split_off(&k) は、k 以上の行だけを返す。
        cache = cache.split_off(&taps[0].0);
        for &(row, _) in taps {
            // entry(row).or_insert_with(..) は、まだ無いときだけ作って入れる。
            cache
                .entry(row)
                .or_insert_with(|| horizontal_row(src, plan, &cols, &table, row));
        }
        // 縦に混ぜて、窓の幅の分の 1 行を pixels に足す。
        mix_row(&cache, taps, window.w as usize, bounded, &mut pixels);
    }
    pixels
}

// 一番近い画素を写す。出力の画素の中心（i + 0.5）が、元の画像のどの画素に落ちるかで選ぶ。色は混ぜないので、元の 8 ビットの値がそのまま出る。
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

// 出力の各番号が写す元の番号。中心 (i + 0.5) の位置は、最後の画素でも元の幅の手前に収まる。
fn nearest_indices(src_len: u32, out_len: u32) -> Vec<usize> {
    let ratio = f64::from(src_len) / f64::from(out_len);
    (0..out_len)
        .map(|index| ((f64::from(index) + 0.5) * ratio).floor() as usize)
        .collect()
}

// 1 つの軸で、start から len だけの範囲に pad を足して、0 から limit の中に切り詰める。(始まり, 長さ) を返す。
fn pad_axis(start: u32, len: u32, pad: u32, limit: u32) -> Result<(u32, u32), ViewError> {
    // 元の範囲が画像の外から始まっているときは、余白で届いてもエラーにする（どこを見たいのか分からない）。
    if start >= limit {
        return Err(ViewError::OutsideImage);
    }
    let begin = start.saturating_sub(pad);
    // 足し算があふれないように、広い整数（u64）で計算してから、画像の端で切る。
    let end = (u64::from(start) + u64::from(len) + u64::from(pad)).min(u64::from(limit));
    // end は limit 以下なので u32 に入る。入らないことは起きないが、unwrap を避けて limit にしておく。
    let end = u32::try_from(end).unwrap_or(limit);
    Ok((begin, end - begin))
}

// 長さ len を倍率 scale で変えて、四捨五入した整数にする。最小 1。長い辺は倍率が max_side に収めているので、上限は見なくてよい。
fn scaled_len(len: u32, scale: f64) -> u32 {
    ((f64::from(len) * scale).round() as u32).max(1)
}

// 方法ごとに、出力の画素列（sRGB 8 ビットの straight alpha）を作る。最初に、切り出す範囲が画像の中かを確かめる。
fn sample_pixels(src: &Image, plan: &ViewPlan, sampling: Sampling) -> Result<Vec<u8>, ViewError> {
    ensure_inside(src, plan)?;
    ensure_output(plan)?;
    Ok(match sampling {
        // Lanczos は、出力の全体を窓にして作る。
        Sampling::Lanczos => lanczos_pixels(src, plan, full_window(plan), false),
        Sampling::Nearest => nearest_pixels(src, plan),
    })
}

// 縦に混ぜる。出力の 1 行ぶん（幅 out_w）を、cache にある横に混ぜた行から作り、sRGB の 8 ビットにして pixels に足す。bounded が true なら、読んだ画素（横も縦も、混ぜた全部）の最小〜最大に収めてから戻す。
fn mix_row(
    cache: &BTreeMap<usize, Vec<f32>>,
    taps: &[(usize, f32)],
    out_w: usize,
    bounded: bool,
    pixels: &mut Vec<u8>,
) {
    for col in 0..out_w {
        let at = col * COLUMN_VALUES;
        let mut sum = [0.0_f32; 4];
        let mut low = [f32::INFINITY; 4];
        let mut high = [f32::NEG_INFINITY; 4];
        for &(row, weight) in taps {
            let values = &cache[&row][at..at + COLUMN_VALUES];
            // zip は 2 つの並びを組にして順に回す。iter_mut は、書き換えながら回す。sum は 4 つなので、混ぜた値の 4 つで止まる。
            for (total, value) in sum.iter_mut().zip(values) {
                *total += weight * value;
            }
            low = [0, 1, 2, 3].map(|c| low[c].min(values[4 + c]));
            high = [0, 1, 2, 3].map(|c| high[c].max(values[8 + c]));
        }
        if bounded {
            // 収める処理は f64 で共通（clone と同じ）。f32 の値は f64 に正確に広がり、収めた値は元の f32 のどれかか間の値なので、f32 に戻しても変わらない。
            let wide = |value: [f32; 4]| value.map(f64::from);
            sum = clamp_to_read(wide(sum), wide(low), wide(high)).map(|value| value as f32);
        }
        pixels.extend(encode(&sum));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Bbox, MAX_SIDE_LIMIT, Sampling, ViewError, ViewPlan, clipped_bbox, normalize, padded_bbox,
        plan_view, resample, resample_window, resample_window_bounded,
    };
    use crate::color::{linear_to_srgb, srgb_to_linear};
    use crate::image::{Image, ImageError};

    // 幅 w・高さ h で、画素ごとに f(x, y) の (r, g, b, a) を入れた画像を作る。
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
    fn やり方の名前は往復できて知らない名前は選べない() {
        for sampling in [Sampling::Lanczos, Sampling::Nearest] {
            assert_eq!(Sampling::from_name(sampling.name()), Some(sampling));
        }
        assert_eq!(Sampling::from_name("lanczos"), Some(Sampling::Lanczos));
        assert_eq!(Sampling::from_name("nearest"), Some(Sampling::Nearest));
        assert_eq!(Sampling::from_name("bicubic"), None);
        assert_eq!(Sampling::from_name("Lanczos"), None);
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

        // 左は 2-5 で 0 まで、下は 95+10+5 で 100 まで。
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
    fn 右か下にはみ出す_bbox_は切り詰めた_bbox_を返す() {
        let bbox = Bbox {
            h: 90,
            w: 100,
            x: 50,
            y: 20,
        };

        assert_eq!(
            clipped_bbox(bbox, 80, 100),
            Some(Bbox {
                h: 80,
                w: 30,
                x: 50,
                y: 20
            })
        );
    }

    #[test]
    fn 画像の中に収まる_bbox_は切り詰めない() {
        let bbox = Bbox {
            h: 5,
            w: 30,
            x: 50,
            y: 5,
        };

        assert_eq!(clipped_bbox(bbox, 80, 10), None);
    }

    #[test]
    fn bbox_は_x_y_幅_高さの形の文字になる() {
        let bbox = Bbox {
            h: 4,
            w: 3,
            x: 1,
            y: 2,
        };

        assert_eq!(bbox.to_string(), "1,2,3,4");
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

        // 7×0.5=3.5→4、3×0.5=1.5→2。倍率は 4/7 と 2/3。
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

        // 倍率は横も縦も 2。原点は (10, 20)。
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
    // 逆向き（キャンバス → 出力 → キャンバス）の往復。上の「座標の往復」は出力 → キャンバス → 出力だけで、しかも横と縦の倍率が同じ（0.3694）なので、縦に横の倍率を使う間違いを見逃す。
    fn キャンバス座標から出力座標へ変換して戻した誤差も1e_9以下で横と縦の倍率は違う() {
        // 幅 777・高さ 334 の範囲。倍率 0.37 を掛けて四捨五入した出力は 287 × 124 なので、横の倍率（287 / 777）と縦の倍率（124 / 334）が違う。
        // 変数 skewed に、Bbox の値を入れる。Bbox { h: .., w: .. } は、名前を付けて値を並べて作る書き方。
        let skewed = Bbox {
            h: 334,
            w: 777,
            x: 41,
            y: 59,
        };
        // 拡大の例。10 × 7 の範囲を 3.3 倍にすると、出力は 33 × 23（23.1 を丸める）。横は 3.3、縦は 3.2857 になる。
        let enlarged = Bbox {
            h: 7,
            w: 10,
            x: 3,
            y: 5,
        };

        // [(a, b), (c, d)] は、組（タプル）の配列。for (bbox, scale) in ... は、組を 2 つの変数に分けながら、1 つずつ取り出して繰り返す。
        for (bbox, scale) in [(skewed, 0.37), (enlarged, 3.3)] {
            // unwrap_or_else(|e| ...) は、失敗のときだけ中を動かす。panic! は、説明を出してテストを落とす。{e:?} は、e を Debug の形で埋める。
            let plan = plan_view(bbox, scale, 1092).unwrap_or_else(|e| panic!("{e:?}"));
            // 出力を整数 px に丸めるので、横と縦の倍率はぴったりは同じにならない。abs() は絶対値。
            // この確認が無いと、scale_x と scale_y を取り違えても落ちないテストになってしまう。
            assert!((plan.scale_x - plan.scale_y).abs() > 1e-6);
            // f64::from は、整数（u32）を小数（f64）に広げる。左上の角の座標。
            let (left, top) = (f64::from(bbox.x), f64::from(bbox.y));

            // 角の点、範囲の中の小数の点、遠い点（1e4 は 10000）。
            for (x, y) in [(left, top), (left + 12.345, top + 6.789), (1e4, 1e4)] {
                // キャンバス → 出力 → キャンバスの順に変換する。
                let (vx, vy) = plan.canvas_to_viewport(x, y);
                let (cx, cy) = plan.viewport_to_canvas(vx, vy);

                // 戻した値と元の値の差が、横も縦も 1e-9 以下。<= は「以下」、&& は「かつ」。
                assert!((cx - x).abs() <= 1e-9 && (cy - y).abs() <= 1e-9);
            }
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
        // 4 画素を 2 画素に。出力の中心 0.5, 1.5 は、元では 1.0, 3.0 → 画素 1 と 3。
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

        // 線形で 0.5 の灰色になる。sRGB の値の平均（127 か 128）ではなく、明るい 188 前後。
        let gray = linear_to_srgb(0.5);
        assert_eq!(pixel(&out, 0, 0), [gray, gray, gray, 255]);
        assert!((187..=188).contains(&gray));
        assert!(srgb_to_linear(gray) > 0.45);
    }

    #[test]
    fn ランツォシュの縮小は窓を広げて細かい縞を平均する() {
        // 60 画素の白黒の縞を 12 画素に（5 画素ごと）。窓を広げないと、出力は真ん中の 1 画素の色（白か黒）になってしまう。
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
        // 9 画素のうち 1 画素だけ透明度 1。9 画素を 1 画素にすると透明度は 0.5/255 より小さくなり、整数では 0 になる。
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
        // 左は不透明な赤、右は透明（色は青）。縮小で混ざった画素の色は赤のまま、透明度だけが下がる。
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
        // 左の 2 画素は赤、右の 2 画素は青。右の 2 画素だけを切り出して縮小しても、赤は混ざらない。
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

    // 固定の値と比べる（縮小・拡大・半透明）。期待値は、別に書いた Python の実装（同じ式を倍精度で計算）の結果と一致することを確かめて固定した。
    // 実装を変えて、出力のバイト列が 1 つでも変わったら落ちる（環境や版で結果が変わらないことの確認）。
    #[test]
    fn ランツォシュの縮小は固定の値と一致する() {
        let image = make(6, 2, |x, y| {
            [
                u8::try_from(x * 40 + y * 10).unwrap_or(0),
                u8::try_from(255 - x * 40).unwrap_or(0),
                u8::try_from(y * 120).unwrap_or(0),
                255,
            ]
        });

        let out = run(&image, whole(&image), 0.5, Sampling::Lanczos);

        assert_eq!((out.width(), out.height()), (3, 1));
        assert_eq!(
            out.pixels(),
            [25, 236, 86, 255, 103, 154, 86, 255, 187, 75, 86, 255]
        );
    }

    #[test]
    fn ランツォシュの拡大は固定の値と一致する() {
        let image = make(3, 2, |x, y| {
            [
                u8::try_from(x * 100 + y * 20).unwrap_or(0),
                u8::try_from(200 - y * 150).unwrap_or(0),
                u8::try_from(30 + x * 90).unwrap_or(0),
                255,
            ]
        });

        let out = run(&image, whole(&image), 2.0, Sampling::Lanczos);

        assert_eq!((out.width(), out.height()), (6, 4));
        assert_eq!(
            out.pixels(),
            [
                0, 208, 23, 255, 0, 208, 41, 255, 63, 208, 91, 255, 131, 208, 149, 255, 184, 208,
                197, 255, 204, 208, 216, 255, 4, 181, 23, 255, 8, 181, 41, 255, 71, 181, 91, 255,
                138, 181, 149, 255, 190, 181, 197, 255, 211, 181, 216, 255, 11, 107, 23, 255, 26,
                107, 41, 255, 83, 107, 91, 255, 149, 107, 149, 255, 202, 107, 197, 255, 223, 107,
                216, 255, 15, 0, 23, 255, 32, 0, 41, 255, 89, 0, 91, 255, 155, 0, 149, 255, 208, 0,
                197, 255, 228, 0, 216, 255
            ]
        );
    }

    #[test]
    fn ランツォシュの半透明の縮小は固定の値と一致する() {
        let image = make(4, 2, |x, y| {
            [
                u8::try_from(255 - x * 60).unwrap_or(0),
                u8::try_from(x * 70).unwrap_or(0),
                u8::try_from(y * 200).unwrap_or(0),
                u8::try_from(255 - x * 70 - y * 30).unwrap_or(0),
            ]
        });

        let out = run(&image, whole(&image), 0.5, Sampling::Lanczos);

        assert_eq!((out.width(), out.height()), (2, 1));
        assert_eq!(out.pixels(), [230, 50, 141, 207, 78, 162, 129, 63]);
    }

    #[test]
    fn 縦に並べても横に並べても同じ結果になる() {
        // 横 1 行の画像と、同じ画素を縦 1 列に並べた画像を同じ倍率で変えると、結果の並びも同じになる（縦の混ぜ方が横と同じ式で、行の入れ替えで崩れない）。
        let value = |i: u32| {
            [
                u8::try_from(i * 13 % 256).unwrap_or(0),
                u8::try_from(i * 29 % 256).unwrap_or(0),
                90,
                u8::try_from(255 - i * 4).unwrap_or(0),
            ]
        };
        let row = make(40, 1, |x, _| value(x));
        let column = make(1, 40, |_, y| value(y));

        for scale in [0.3, 2.5] {
            let across = run(&row, whole(&row), scale, Sampling::Lanczos);
            let down = run(&column, whole(&column), scale, Sampling::Lanczos);

            // 細い方の軸も同じ倍率で変わる（最小 1 px）ので、横の画像は 1 行目、縦の画像は 1 列目だけを比べる。
            let first_row: Vec<u8> = (0..across.width())
                .flat_map(|x| pixel(&across, x, 0))
                .collect();
            let first_column: Vec<u8> = (0..down.height())
                .flat_map(|y| pixel(&down, 0, y))
                .collect();

            assert_eq!(across.width(), down.height());
            assert!(first_row == first_column);
        }
    }

    #[test]
    fn 幅か高さが0の範囲は計画を作らず断る() {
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

        assert_eq!(plan_view(wide, 1.0, 1092), Err(ViewError::EmptyBbox));
        assert_eq!(plan_view(tall, 1.0, 1092), Err(ViewError::EmptyBbox));
    }

    #[test]
    fn 手で作った大きさ0の計画は変換せず断る() {
        let image = make(4, 4, |_, _| [1, 2, 3, 255]);
        let good = plan_view(whole(&image), 1.0, 1092).unwrap_or_else(|e| panic!("{e:?}"));
        let empty_src = ViewPlan {
            src: Bbox { h: 0, ..good.src },
            ..good
        };
        let empty_out = ViewPlan { out_w: 0, ..good };

        for sampling in [Sampling::Lanczos, Sampling::Nearest] {
            assert_eq!(
                resample(&image, &empty_src, sampling),
                Err(ViewError::EmptyBbox)
            );
            assert_eq!(
                resample(&image, &empty_out, sampling),
                Err(ViewError::Image(ImageError::Empty))
            );
        }
    }

    #[test]
    // 上限は 512 MiB（134217728 画素）。1 つ超える大きさを、横長と縦長で作る。Nearest を先に試す（確保を断らないと、ここで大きな確保が始まる）。
    fn 手で作った出力が大きすぎる計画は確保せずに断る() {
        let image = make(4, 4, |_, _| [1, 2, 3, 255]);
        let good = plan_view(whole(&image), 1.0, 1092).unwrap_or_else(|e| panic!("{e:?}"));
        // 134217729 × 1 × 4 バイトは、上限（512 MiB）を 4 バイト超える。
        let too_wide = ViewPlan {
            out_w: (1 << 27) + 1,
            out_h: 1,
            ..good
        };
        let too_tall = ViewPlan {
            out_w: 1,
            out_h: (1 << 27) + 1,
            ..good
        };

        for plan in [too_wide, too_tall] {
            for sampling in [Sampling::Nearest, Sampling::Lanczos] {
                assert_eq!(
                    resample(&image, &plan, sampling),
                    Err(ViewError::Image(ImageError::TooLarge))
                );
            }
        }
    }

    #[test]
    // 幅だけ・高さだけ・両方が 0 の計画は、ensure_output が確保の前に Empty で断る。ensure_output を外しても、最後の Image::new が同じ Empty を返すので、結果は変わらない（この試験は、断る種類を固定するためのもの）。
    fn 手で作った出力が0の計画は確保せずに断る() {
        let image = make(4, 4, |_, _| [1, 2, 3, 255]);
        let good = plan_view(whole(&image), 1.0, 1092).unwrap_or_else(|e| panic!("{e:?}"));
        let no_width = ViewPlan { out_w: 0, ..good };
        let no_height = ViewPlan { out_h: 0, ..good };
        let neither = ViewPlan {
            out_h: 0,
            out_w: 0,
            ..good
        };

        for plan in [no_width, no_height, neither] {
            for sampling in [Sampling::Nearest, Sampling::Lanczos] {
                assert_eq!(
                    resample(&image, &plan, sampling),
                    Err(ViewError::Image(ImageError::Empty))
                );
            }
        }
    }

    #[test]
    fn 重みの合計が0に近いときは一番近い画素だけを使う() {
        let zero = normalize(vec![(2, 0.5), (3, -0.5)], 3);
        let normal = normalize(vec![(2, 1.0), (3, 3.0)], 3);

        assert_eq!(zero, vec![(3, 1.0)]);
        assert_eq!(normal, vec![(2, 0.25), (3, 0.75)]);
    }

    // ここから resample_window のテスト。
    // 半透明も含めて、位置ごとに色が違う画像。
    fn mixed_image(w: u32, h: u32) -> Image {
        make(w, h, |x, y| {
            [
                u8::try_from(x * 37 % 256).unwrap_or(0),
                u8::try_from(y * 53 % 256).unwrap_or(0),
                u8::try_from((x + y) * 11 % 256).unwrap_or(0),
                [255, 128, 40, 255][((x + y) % 4) as usize],
            ]
        })
    }

    fn plan_of(image: &Image, out_w: u32, out_h: u32) -> ViewPlan {
        ViewPlan {
            out_h,
            out_w,
            scale_x: f64::from(out_w) / f64::from(image.width()),
            scale_y: f64::from(out_h) / f64::from(image.height()),
            src: whole(image),
        }
    }

    #[test]
    fn 窓だけ作った画素は全体を作って切り出した画素と完全に同じになる() {
        // 13×9 の、透明度も色もばらばらな画像。
        let image = mixed_image(13, 9);
        // 拡大・等倍・縮小（横と縦で別の倍率も）。窓は、角・内側・1 画素・全体。
        for (out_w, out_h) in [(40, 27), (13, 9), (5, 4), (26, 3)] {
            // 全体を out_w × out_h にする計画。
            let plan = plan_of(&image, out_w, out_h);
            // 全体を作る（期待の値）。
            let full = resample(&image, &plan, Sampling::Lanczos).expect("作れる");
            // 窓を 1 つずつ試す。
            for window in [
                Bbox {
                    h: 1,
                    w: 1,
                    x: 0,
                    y: 0,
                },
                Bbox {
                    h: 1,
                    w: 1,
                    x: out_w - 1,
                    y: out_h - 1,
                },
                Bbox {
                    h: out_h.min(3),
                    w: out_w.min(4),
                    x: (out_w - out_w.min(4)) / 2,
                    y: (out_h - out_h.min(3)) / 2,
                },
                Bbox {
                    h: out_h,
                    w: out_w,
                    x: 0,
                    y: 0,
                },
            ] {
                // 窓の分だけ作る。
                let part = resample_window(&image, &plan, window).expect("作れる");

                // 窓の大きさの画像になる。
                assert_eq!((part.width(), part.height()), (window.w, window.h));
                // 窓の中の画素を 1 つずつ。0..n は 0 から n の手前まで。
                for y in 0..window.h {
                    // 横も同じ。
                    for x in 0..window.w {
                        assert_eq!(
                            // 窓の画素が、全体の中の同じ位置の画素と完全に同じ（失敗したときは、下の文字列を表示する）。
                            pixel(&part, x, y),
                            pixel(&full, window.x + x, window.y + y),
                            "{out_w}x{out_h} {window:?} ({x}, {y})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn 巨大な出力でも窓が小さければ窓の大きさの画像になる() {
        // 4×4 の画像。
        let image = mixed_image(4, 4);
        // 出力は 16384×8192（画素列 512MiB の上限ちょうど）。全体を作れば何秒もかかり、512MiB を確保する。窓は 2×2。
        let plan = plan_of(&image, 16_384, 8_192);
        let window = Bbox {
            h: 2,
            w: 2,
            x: 16_000,
            y: 8_000,
        };

        // 巨大な出力のうち、窓の 2×2 だけを作る。
        let part = resample_window(&image, &plan, window).expect("作れる");

        // 窓と同じ 2×2 の画像。
        assert_eq!((part.width(), part.height()), (2, 2));
    }

    #[test]
    fn 窓が空か出力からはみ出すなら断る() {
        let image = mixed_image(4, 4);
        // 8×8 の出力。
        let plan = plan_of(&image, 8, 8);
        // at は、位置と大きさを決めて窓を作るクロージャ。
        let at = |x, y, w, h| resample_window(&image, &plan, Bbox { h, w, x, y });

        // 幅 0 は空。
        assert_eq!(at(0, 0, 0, 1), Err(ViewError::Image(ImageError::Empty)));
        // 高さ 0 も空。
        assert_eq!(at(0, 0, 1, 0), Err(ViewError::Image(ImageError::Empty)));
        // 右にはみ出す。
        assert_eq!(at(7, 0, 2, 1), Err(ViewError::OutsideImage));
        // 下にはみ出す。
        assert_eq!(at(0, 7, 1, 2), Err(ViewError::OutsideImage));
        // u32 の最大の位置でも、あふれずに断る。
        assert_eq!(at(u32::MAX, 0, 2, 1), Err(ViewError::OutsideImage));
        // 右下の端の 1 画素は作れる。
        assert!(at(7, 7, 1, 1).is_ok());
    }

    #[test]
    fn 透明度が_1_を超えて出ても_1_に収めてから色を戻す() {
        // 透明 2 画素と、不透明な灰色 2 画素を、8 画素に拡大する。Lanczos は境目で、不透明な側の透明度が 1 を上回る（負の重み）。
        let pixels = vec![
            0, 0, 0, 0, 0, 0, 0, 0, 128, 128, 128, 255, 128, 128, 128, 255,
        ];
        // 4×1 の画像。
        let image = Image::new(4, 1, pixels).expect("作れる");
        // 8×1 に拡大する計画。
        let plan = plan_of(&image, 8, 1);

        // Lanczos で拡大する。
        let out = resample(&image, &plan, Sampling::Lanczos).expect("作れる");

        // 境目のすぐ内側（5 番目と 6 番目）は、透明度を 1 に収めるので 255。色は、収めた透明度で割るので、元の灰色 128 より明るい側にずれる。収めなければ、透明度（1 超え）で割って 128 のままになる。
        assert_eq!(&out.pixels()[5 * 4..5 * 4 + 4], &[134, 134, 134, 255]);
        // 6 番目の画素も、元より少し明るい。
        assert_eq!(&out.pixels()[6 * 4..6 * 4 + 4], &[132, 132, 132, 255]);
        // 透明側の負の透明度は 0 に収まり、透明（色も 0）になる。
        assert_eq!(&out.pixels()[4..12], &[0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn 収める拡大は境目の行きすぎだけを抑え_view_の拡大は収めない() {
        // 暗い灰色 60 と明るい灰色 180 の境目（4 画素ずつ）。縦は 1 画素。
        let image = make(8, 1, |x, _| {
            let v = if x < 4 { 60 } else { 180 };
            [v, v, v, 255]
        });
        let plan = plan_view(whole(&image), 2.0, 1092).unwrap_or_else(|e| panic!("計画: {e:?}"));
        let window = Bbox {
            h: plan.out_h,
            w: plan.out_w,
            x: 0,
            y: 0,
        };

        let free =
            resample(&image, &plan, Sampling::Lanczos).unwrap_or_else(|e| panic!("変換: {e:?}"));
        let bounded = resample_window_bounded(&image, &plan, window)
            .unwrap_or_else(|e| panic!("変換: {e:?}"));

        // 収めない view の拡大は、境目で 60 を下回り 180 を上回る。収めた拡大は、全部 60〜180。
        assert!(free.pixels().chunks(4).any(|p| p[0] < 60));
        assert!(free.pixels().chunks(4).any(|p| p[0] > 180));
        assert!(
            bounded
                .pixels()
                .chunks(4)
                .all(|p| (60..=180).contains(&p[0]))
        );
        // 境目から遠い、行きすぎない画素は同じ。
        assert_eq!(&bounded.pixels()[..4], &free.pixels()[..4]);
    }
}
