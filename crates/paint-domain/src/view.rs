// paint view の計算（DESIGN §5・§6）。キャンバスの一部（bbox）を切り出して、指定の倍率で拡大・縮小した画像を作る。
// ここは計算だけ。ファイルへの保存や JSON は paint-infra と paint-cli が受け持つ。

use crate::color::{linear_table, linear_to_srgb};
use crate::image::{Image, ImageError};

// 出力の長い辺の既定値（px）。AI に見せる画像の大きさの目安。
pub const DEFAULT_MAX_SIDE: u32 = 1092;
// --max-side に許す上限。8192 × 8192 × 4 バイトは 256 MiB で、画像の大きさの上限（MAX_BYTES）に収まる。
pub const MAX_SIDE_LIMIT: u32 = 8192;

// Lanczos の窓の広さ（片側 3 画素）。この外の画素は混ぜない。
const LANCZOS_REACH: f64 = 3.0;

// 切り出す範囲。x, y は左上、w, h は幅と高さ（キャンバスの画素の単位）。
// Copy は、代入しても元の値がそのまま使える（コピーされる）印。小さい値の型に付ける。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bbox {
    pub h: u32,
    pub w: u32,
    pub x: u32,
    pub y: u32,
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

/// 切り出す範囲から、出力の大きさと実際の倍率を決める。
/// 倍率は scale と「長い辺が max_side に収まる倍率」の小さい方。出力の幅と高さは四捨五入して整数にし（最小 1）、scale_x と scale_y は丸めたあとの値で計算し直す。
/// # Errors
/// scale が 0 以下か有限でないとき、max_side が 0 か `MAX_SIDE_LIMIT` を超えるとき。
pub fn plan_view(src: Bbox, scale: f64, max_side: u32) -> Result<ViewPlan, ViewError> {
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
/// 切り出す範囲が画像からはみ出しているとき。
pub fn resample(src: &Image, plan: &ViewPlan, sampling: Sampling) -> Result<Image, ViewError> {
    let pixels = sample_pixels(src, plan, sampling)?;
    // map_err は、エラーの型を変える。ImageError を ViewError::Image に包む（ViewError::Image は関数として呼べる）。
    Image::new(plan.out_w, plan.out_h, pixels).map_err(ViewError::Image)
}

// 出力の 1 画素が混ぜる、横か縦の元の画素と重み。窓は sin を使う Lanczos（a=3）。縮小のときは窓を広げて、間引きで細かい模様がちらつかないようにする。
// 窓が元の画像の外に出る分は、端の画素に足す。重みの合計は 1 にそろえる。
fn lanczos_taps(src_len: u32, out_len: u32) -> Taps {
    let ratio = f64::from(src_len) / f64::from(out_len);
    let stretch = ratio.max(1.0);
    let reach = LANCZOS_REACH * stretch;
    let last = i64::from(src_len) - 1;
    // (0..out_len) は 0 から out_len の手前までの範囲。map で 1 つずつ変えて、collect で Vec にまとめる。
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

// Lanczos の重み。x=0 で 1。それ以外は sinc(x) × sinc(x/3)。呼ぶ側が |x| ≤ 3 の範囲だけを渡す。
fn lanczos(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    let pi_x = std::f64::consts::PI * x;
    LANCZOS_REACH * libm::sin(pi_x) * libm::sin(pi_x / LANCZOS_REACH) / (pi_x * pi_x)
}

// 横に混ぜる。切り出した範囲の行ごとに、出力の幅の分だけ、線形・premultiplied の 4 値（赤・緑・青・透明度）を作って並べる。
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

// 線形・premultiplied の 4 値から、sRGB の 8 ビットの画素 (r, g, b, a) に戻す。はみ出した値は 0.0〜1.0 に収め、透明度で割って straight に戻す。
fn encode(pixel: &[f32]) -> [u8; 4] {
    let alpha = pixel[3].clamp(0.0, 1.0);
    let alpha8 = (alpha * 255.0).round() as u8;
    // 透明度が 0 の画素は、色に意味が無いので 0 にそろえる。
    if alpha8 == 0 {
        return [0, 0, 0, 0];
    }
    let color = |value: f32| linear_to_srgb((value / alpha).clamp(0.0, 1.0));
    [color(pixel[0]), color(pixel[1]), color(pixel[2]), alpha8]
}

// 切り出した範囲が画像の中に収まっているか。収まっていなければエラーにする。
fn ensure_inside(src: &Image, area: Bbox) -> Result<(), ViewError> {
    let right = u64::from(area.x) + u64::from(area.w);
    let bottom = u64::from(area.y) + u64::from(area.h);
    if right > u64::from(src.width()) || bottom > u64::from(src.height()) {
        return Err(ViewError::OutsideImage);
    }
    Ok(())
}

// Lanczos で混ぜる。横 → 縦の順に混ぜて、最後に sRGB の画素に戻す。
fn lanczos_pixels(src: &Image, plan: &ViewPlan) -> Vec<u8> {
    let cols = lanczos_taps(plan.src.w, plan.out_w);
    let rows = lanczos_taps(plan.src.h, plan.out_h);
    let across = horizontal(src, plan, &cols);
    let mixed = vertical(&across, plan.out_w as usize, &rows);
    // as_chunks は、4 つずつの組に分ける（端数は捨てる。長さはいつも 4 の倍数）。flat_map は、1 組ごとに作った 4 バイトを 1 列につなぐ。
    let (chunks, _) = mixed.as_chunks::<4>();
    chunks.iter().flat_map(|pixel| encode(pixel)).collect()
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
        .map(|index| {
            (((f64::from(index) + 0.5) * ratio).floor() as usize).min(src_len as usize - 1)
        })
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
    ensure_inside(src, plan.src)?;
    Ok(match sampling {
        Sampling::Lanczos => lanczos_pixels(src, plan),
        Sampling::Nearest => nearest_pixels(src, plan),
    })
}

// 縦に混ぜる。横に混ぜたあとの値（幅 out_w）を、出力の高さの分だけ混ぜる。
fn vertical(across: &[f32], out_w: usize, rows: &Taps) -> Vec<f32> {
    let mut mixed = Vec::with_capacity(rows.len() * out_w * 4);
    for taps in rows {
        for col in 0..out_w {
            let mut sum = [0.0_f32; 4];
            for &(row, weight) in taps {
                let at = (row * out_w + col) * 4;
                // zip は 2 つの並びを組にして順に回す。iter_mut は、書き換えながら回す。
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
}
