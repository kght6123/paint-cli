// paint fill の計算（DESIGN §4）。範囲の被覆率マスクを使って、画像に単色を塗る。ここは計算だけ。
// 合成は f32 の線形・premultiplied で行い、結果は straight alpha の sRGB 8bit に丸めて確定する。マスクが 0 の画素（範囲の外、ぼかしの外）は、バイトをそのまま残す。

// color.rs の、線形の値の表と、線形から sRGB への変換を使う（view と同じ部品）。
use crate::color::{linear_table, linear_to_srgb};
use crate::image::{Image, ImageError};
// Mask は、region.rs の被覆率マスク（画素ごとの 0.0〜1.0）。
use crate::region::Mask;

// 色。赤・緑・青・透明度の順の 4 バイト（straight alpha の sRGB 8bit）。画像の 1 画素と同じ並び。
// type は別名。[u8; 4] は、u8 を 4 つ並べた配列（長さが型に入っている）。
pub type Rgba = [u8; 4];

/// 線形の色（赤・緑・青。straight で、透明度は掛けない）と、透明度（0.0〜1.0）の組。
// type は別名（Rgba と同じ）。(A, B) は、型の違う値を 1 つにした組（タプル。Point と同じ）。1 つ目は f32 が 3 つの配列、2 つ目は f64。
pub type LinearPaint = ([f32; 3], f64);

// 色の書き方の誤り。BadDigit は 16 進の数字でない文字、BadLength は桁の数が 6 でも 8 でもない、NoHash は先頭に # が無い。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
// #[derive(Clone, Copy, Debug, Eq, PartialEq)] は、複製・コピー・デバッグ表示・== の比べ方を自動で作る。中身を持たない形だけの enum なので、全部付けられる。
pub enum ColorError {
    BadDigit,
    BadLength,
    NoHash,
}

/// 色を `#rrggbb`（不透明）か `#rrggbbaa` で書いた文字から読む。16 進の数字は大文字でも小文字でもよい。先頭の `#` は必須。
/// # Errors
/// `#` が無いとき、桁の数が 6 でも 8 でもないとき、16 進の数字でない文字があるとき。
pub fn parse_color(text: &str) -> Result<Rgba, ColorError> {
    // strip_prefix は、先頭が # ならそれを外した残りを Some で返し、違えば None。ok_or は、None を指定した Err にする。? は、Err ならその場で関数を抜ける。
    let digits = text.strip_prefix('#').ok_or(ColorError::NoHash)?;
    // len() は、文字ではなくバイトの数。16 進の数字は 1 文字 1 バイトなので、桁の数として数えられる（日本語などは 3 バイトで、桁が合わなくなる）。
    if digits.len() != 6 && digits.len() != 8 {
        return Err(ColorError::BadLength);
    }
    // [255; 4] は、255 を 4 つ並べた配列。6 桁のときは、透明度（4 つめ）は、この 255（不透明）のまま残る。
    let mut color = [255; 4];
    // 2 文字ずつ、赤・緑・青（・透明度）に入れる。6 桁なら、透明度は 255 のまま残る。
    // iter_mut は、要素を書き換える借り方で順に取り出す。chunks(2) は、2 バイトずつに区切る。zip は、2 つの並びを組にして、短い方で止まる。
    for (slot, pair) in color.iter_mut().zip(digits.as_bytes().chunks(2)) {
        // * は、借りている先の値に書き込む。数字でなければ、BadDigit で抜ける。
        *slot = hex_pair(pair).ok_or(ColorError::BadDigit)?;
    }

    // 最後の式が、戻り値。
    Ok(color)
}

/// 色を、小文字の `#rrggbbaa` にする。ログには、いつもこの形で書く。
#[must_use]
// Rgba は Copy なので、借りずに値で受け取る。
pub fn format_color(color: Rgba) -> String {
    format!(
        // {:02x} は、16 進の小文字で、2 桁に満たなければ 0 を足す（1 → 01）。
        "#{:02x}{:02x}{:02x}{:02x}",
        color[0], color[1], color[2], color[3]
    )
}

/// 画像のうち、マスクが 0 でない画素に、色を重ねる（source-over）。重ねる強さは、マスクの値 × 色の透明度。
/// 計算は線形の f32（premultiplied）で、確定は sRGB 8bit の straight alpha。マスクが 0 の画素と、色の透明度が 0 の画素は、バイトを 1 つも変えない。
/// # Errors
/// 画像を作れないとき（元の画像と同じ大きさなので、ふつうは起きない）。
// image は借りるだけで、元の画像は変えない。結果は、新しい Image。
pub fn fill_image(image: &Image, mask: &Mask, color: Rgba) -> Result<Image, ImageError> {
    // 塗る色は、どの画素でも同じ。composite に、「画素ごとに重ねる色」を返す関数として渡す。|_, _| は、位置を使わない引数。
    composite(image, mask, |_, _| Some(color))
}

/// 画像のうち、マスクが 0 でない画素に、`source(x, y)` が返す色を重ねる（source-over）。強さは、マスクの値 × その色の透明度。
/// `source` が None を返す画素（重ねるものが無い）は、強さ 0 と同じで、バイトに触れない。計算は `fill_image` と同じ（線形の f32・premultiplied、確定は sRGB 8bit の straight alpha）。
/// # Errors
/// 画像を作れないとき（元の画像と同じ大きさなので、ふつうは起きない）。
// impl Fn(u32, u32) -> Option<Rgba> は、「画素の位置を受け取って、重ねる色（あれば）を返す関数」なら何でも渡せる。
pub fn composite(
    // 引数は 名前: 型。& は借りる（読むだけ）。composite は fill_image と同じ借り方。
    image: &Image,
    mask: &Mask,
    // Fn は、何度呼んでも状態を変えない関数の約束。引数は (x, y)、戻り値は Option<Rgba>（Some は重ねる色、None は重ねない）。
    source: impl Fn(u32, u32) -> Option<Rgba>,
) -> Result<Image, ImageError> {
    // 8bit の色を、線形の色と透明度（0.0〜1.0）にして、composite_linear に渡す。線形の値の表は、composite_linear が 1 回だけ作ったものを受け取る（powf を何度も呼ばない）。
    // |x, y, table| { ... } は、3 つの引数を取るクロージャ（説明済み）。composite_linear が、画素ごとに呼ぶ。外の変数 source を借りて使える。
    composite_linear(image, mask, |x, y, table| {
        // Option の map は、Some のときだけクロージャで中身を変え、None はそのまま None にする（説明済み）。ここでは 8bit の色を、（線形の色, 透明度）の組にする。
        source(x, y).map(|color| {
            // 赤・緑・青を、table から引いた線形の値にする。usize::from(u8) は、番号に使える整数に広げる（失敗しない）。透明度は色ではなく、別に返す。
            let paint = [
                table[usize::from(color[0])],
                table[usize::from(color[1])],
                table[usize::from(color[2])],
            ];
            // (a, b) は組。; が無い最後の式なので、このクロージャの値（Some の中身）になる。f64::from(u8) は広げる変換で、255 で割って 0.0〜1.0 の透明度にする。
            (paint, f64::from(color[3]) / 255.0)
        })
    })
}

/// `composite` と同じ重ね方で、重ねる色を線形の値で受け取る。8bit に丸める前の色（gradient の補間の結果など）を、そのまま重ねられる。
/// # Errors
/// 画像を作れないとき（元の画像と同じ大きさなので、ふつうは起きない）。
pub fn composite_linear(
    image: &Image,
    mask: &Mask,
    // 引数は (x, y, 線形の値の表)。戻り値の Some は、重ねる線形の色と透明度。None は重ねない。表は、0〜255 の sRGB を線形にした値で、色を線形にするときに使える。
    // impl Fn(...) -> ... は、composite の source と同じ書き方（説明済み）。引数が 3 つになり、&[f32; 256] は、長さ 256 の配列を借りる型。戻り値の型に、別名 LinearPaint を使っている。
    source: impl Fn(u32, u32, &[f32; 256]) -> Option<LinearPaint>,
) -> Result<Image, ImageError> {
    // 0〜255 の線形の値の表を 1 回だけ作り、画素ごとに引く。下の画素を線形にする blend と、source に渡す。
    let table = linear_table();
    let width = image.width();
    // to_vec() は、借りたスライスの複製（持ち主のある Vec）。mut は、あとで書き換える印。元の画像は変えない。
    let mut pixels = image.pixels().to_vec();

    // 値を持つ範囲（窓）が無ければ、何も塗らない。
    if let Some(bounds) = mask.bounds() {
        // saturating_add は、あふれたら上限で止まる足し算。min で、画像の幅を超えないように切る（マスクが画像より大きくても、画像の外は触らない）。
        let right = bounds.x.saturating_add(bounds.width).min(width);
        let bottom = bounds.y.saturating_add(bounds.height).min(image.height());
        // a..b は、a から b の手前まで。窓の中だけを、上の行から順に回る。
        for y in bounds.y..bottom {
            for x in bounds.x..right {
                // 重ねる色が無い画素は触れない。
                // Some((paint, alpha)) は、Some の中の組を、paint と alpha の 2 つの名前に分けて取り出す（if let の中でも、組を分けられる）。&table は、表を借りて渡す。
                if let Some((paint, alpha)) = source(x, y, &table) {
                    // 重ねる強さ = マスクの値 × 色の透明度。f64 で掛けてから、as f32 で f32 に変える（合成は f32）。
                    let weight = (mask.get(x, y) * alpha) as f32;
                    // 強さが 0 の画素（範囲の外・ぼかしの外・色が透明）は、バイトに触れない。
                    if weight > 0.0 {
                        // 画素の先頭のバイトの番号。1 行ずつ左から右に並び、1 画素が 4 バイト。as usize は、番号に使える整数への型の変換。
                        let at = (y as usize * width as usize + x as usize) * 4;
                        // pixels[a..b] は、a から b の手前までのスライス。& で借りて、blend に渡す。
                        let blended = blend(&pixels[at..at + 4], paint, weight, &table);
                        // copy_from_slice は、同じ長さのスライスの中身を、まるごと書き込む。
                        pixels[at..at + 4].copy_from_slice(&blended);
                    }
                }
            }
        }
    }

    // 幅×高さ×4 と長さが合うかを確かめて、Image にする。失敗は ImageError。
    Image::new(width, image.height(), pixels)
}

// 16 進の 2 文字（2 バイト）を、0〜255 の数にする。数字でなければ None。
// Option は、読めなければ None。
fn hex_pair(pair: &[u8]) -> Option<u8> {
    // first() は先頭の要素（無ければ None）。* で、借りた u8 を取り出す。char::from(u8) は、1 バイトの文字。to_digit(16) は、16 進の数字なら Some(0〜15)、そうでなければ None。? は、None ならその場で None を返す。
    let high = char::from(*pair.first()?).to_digit(16)?;
    // get(1) は 2 つめの要素（無ければ None）。
    let low = char::from(*pair.get(1)?).to_digit(16)?;
    // try_from は、入りきらなければ Err。ok() で Option にする。
    u8::try_from(high * 16 + low).ok()
}

// 1 画素に、線形の色 paint を強さ weight（0.0 より大きく 1.0 以下）で重ねる。
// 重ねたあとの透明度 = weight + 元の透明度 × (1 − weight)。色は、premultiplied のまま足してから、透明度で割って straight に戻す。
// dst は、下の画素の 4 バイト。table は、0〜255 の線形の値の表（&[f32; 256] は、長さ 256 の配列を借りる型）。
fn blend(dst: &[u8], paint: [f32; 3], weight: f32, table: &[f32; 256]) -> [u8; 4] {
    // 下の画素の透明度（0.0〜1.0）。
    let dst_alpha = f32::from(dst[3]) / 255.0;
    // 下の色が残る割合。
    let keep = 1.0 - weight;
    // 重ねたあとの透明度。clamp は、範囲の外の値を端に寄せる。
    let alpha = (weight + dst_alpha * keep).clamp(0.0, 1.0);
    // round() は四捨五入。as u8 は、0〜255 の整数への型の変換。
    let alpha8 = (alpha * 255.0).round() as u8;
    // 丸めて透明度が 0 になる画素は、色を透明度で割れない。この画素は、元の透明度も 0 だった画素だけ（重ねるほど透明度は上がる）。範囲の外の画素と同じく、元の色のバイトをそのまま残す。
    if alpha8 == 0 {
        return [dst[0], dst[1], dst[2], 0];
    }
    // channel は、赤（0）・緑（1）・青（2）の 1 つを計算するクロージャ（その場で書く無名関数）。|index: usize| は引数。外の変数（paint・weight・table・dst・keep・alpha）をそのまま使える。
    let channel = |index: usize| {
        // premultiplied（透明度を掛けた）の線形の値で足す。塗る色 × 強さ + 下の色 × 下の透明度 × 残る割合。
        let mixed = paint[index] * weight + table[usize::from(dst[index])] * dst_alpha * keep;
        // 透明度で割って straight に戻し、収めてから sRGB の 0〜255 にする。
        linear_to_srgb((mixed / alpha).clamp(0.0, 1.0))
    };

    // クロージャは、関数のように ( ) で呼ぶ。
    [channel(0), channel(1), channel(2), alpha8]
}

#[cfg(test)]
mod tests {
    use super::{ColorError, fill_image, format_color, parse_color};
    use crate::image::Image;
    use crate::region::{Mask, Point, region_mask};

    // 一辺 w×h の画像。画素ごとに色と透明度が違う（不透明・半透明・ほぼ透明・透明が混ざる）。
    // テスト用の画像。画素ごとに色と透明度が違う。
    fn patterned(width: u32, height: u32) -> Image {
        let mut pixels = Vec::new();
        for index in 0..(width * height) {
            let value = u8::try_from(index % 251).unwrap_or(0);
            // [...] の配列に、番号を付けて 1 つ取り出す。値は 4 つの透明度の繰り返し。
            let alpha = [255, 128, 1, 0][usize::try_from(index % 4).unwrap_or(0)];
            pixels.extend_from_slice(&[value, 255 - value, 90, alpha]);
        }
        Image::new(width, height, pixels).expect("作れる")
    }

    // 画像の 1 画素の 4 バイト。
    // 画素 (x, y) の 4 バイトを、配列で返す。
    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * image.width() + x) * 4) as usize;
        [
            image.pixels()[at],
            image.pixels()[at + 1],
            image.pixels()[at + 2],
            image.pixels()[at + 3],
        ]
    }

    // 左上 (x0, y0)、右下 (x1, y1) の四角形のマスク。
    // 四角形のマスクを作る補助。
    fn square(x0: f64, y0: f64, x1: f64, y1: f64, feather: f64, width: u32, height: u32) -> Mask {
        // vec![ ... ] は、Vec を値の並びから作るマクロ。
        let polygon: Vec<Point> = vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        region_mask(&polygon, feather, width, height).expect("作れる")
    }

    #[test]
    // assert_eq! の最後の引数は、失敗したときに出す文（{x}・{y} に値が入る）。
    fn 不透明な色で塗ると中の画素は下の色にかかわらずその色になる() {
        let image = patterned(6, 4);
        let mask = square(1.0, 1.0, 5.0, 3.0, 0.0, 6, 4);

        let filled = fill_image(&image, &mask, [10, 200, 30, 255]).expect("塗れる");

        for y in 1..3 {
            for x in 1..5 {
                assert_eq!(pixel(&filled, x, y), [10, 200, 30, 255], "({x}, {y})");
            }
        }
    }

    #[test]
    fn 範囲の外とぼかしの外の画素は_8bit_で1つも変わらない() {
        let image = patterned(40, 30);
        let mask = square(10.0, 8.0, 22.5, 19.5, 2.0, 40, 30);
        let bounds = mask.bounds().expect("範囲がある");

        let filled = fill_image(&image, &mask, [250, 10, 10, 200]).expect("塗れる");

        // mut は、あとで書き換える印。窓の中で、変わった画素を数える。
        let mut changed = 0;
        for y in 0..30 {
            for x in 0..40 {
                let inside = x >= bounds.x
                    && x < bounds.x + bounds.width
                    && y >= bounds.y
                    && y < bounds.y + bounds.height;
                if !inside {
                    assert_eq!(pixel(&filled, x, y), pixel(&image, x, y), "({x}, {y})");
                } else if pixel(&filled, x, y) != pixel(&image, x, y) {
                    changed += 1;
                }
            }
        }
        assert!(changed > 100, "範囲の中は塗られている: {changed}");
    }

    #[test]
    fn マスクが0の画素は範囲の窓の中でも変わらない() {
        let image = patterned(12, 12);
        // 三角形なので、窓（外接する四角をぼかしの半径だけ広げたもの）の、斜辺から遠い角は 0 になる。
        let polygon: Vec<Point> = vec![(2.0, 2.0), (9.0, 2.0), (2.0, 9.0)];
        let mask = region_mask(&polygon, 1.0, 12, 12).expect("作れる");
        let bounds = mask.bounds().expect("範囲がある");

        let filled = fill_image(&image, &mask, [0, 0, 255, 255]).expect("塗れる");

        let mut zero = 0;
        for y in bounds.y..bounds.y + bounds.height {
            for x in bounds.x..bounds.x + bounds.width {
                if mask.get(x, y) == 0.0 {
                    zero += 1;
                    assert_eq!(pixel(&filled, x, y), pixel(&image, x, y), "({x}, {y})");
                }
            }
        }
        assert!(zero > 0, "窓の角には 0 の画素がある");
    }

    #[test]
    fn 半透明の色は下の色と線形で混ざり透明度が足される() {
        let mut pixels = vec![255, 255, 255, 255];
        pixels.extend_from_slice(&[0, 0, 0, 0]);
        let image = Image::new(2, 1, pixels).expect("作れる");
        let mask = square(0.0, 0.0, 2.0, 1.0, 0.0, 2, 1);

        let filled = fill_image(&image, &mask, [255, 0, 0, 128]).expect("塗れる");

        // 白の上の半透明の赤: 赤は 255、緑と青は線形で (1 − 128/255) だけ残って 187。透明な画素の上は、色はそのままで透明度が 128。
        assert_eq!(pixel(&filled, 0, 0), [255, 187, 187, 255]);
        assert_eq!(pixel(&filled, 1, 0), [255, 0, 0, 128]);
    }

    #[test]
    fn 半透明の下の色も透明度で重みづけして混ぜる() {
        let image = Image::new(1, 1, vec![100, 100, 100, 128]).expect("作れる");
        let mask = square(0.0, 0.0, 1.0, 1.0, 0.0, 1, 1);

        let filled = fill_image(&image, &mask, [255, 255, 255, 128]).expect("塗れる");

        // 強さ 128/255 で白を重ねる。透明度 = 0.502 + 0.502 × 0.498 = 0.752（192）。色は premultiplied で足して、透明度で割る。
        assert_eq!(pixel(&filled, 0, 0), [219, 219, 219, 192]);
    }

    #[test]
    fn 被覆率が4分の1の画素は線形で4分の1だけ混ざる() {
        let image = Image::new(2, 1, vec![0, 0, 0, 255, 0, 0, 0, 255]).expect("作れる");
        let mask = square(0.0, 0.0, 1.25, 1.0, 0.0, 2, 1);

        let filled = fill_image(&image, &mask, [255, 255, 255, 255]).expect("塗れる");

        // 1 画素めは被覆率 1（白）、2 画素めは 0.25。線形の 0.25 は sRGB で 136.96 → 137。
        assert_eq!(pixel(&filled, 0, 0), [255, 255, 255, 255]);
        assert_eq!(pixel(&filled, 1, 0), [137, 137, 137, 255]);
    }

    #[test]
    fn 重ねたあとの透明度が0に丸められる画素は元の色のバイトのまま残る() {
        let image = Image::new(2, 1, vec![10, 20, 30, 0, 10, 20, 30, 0]).expect("作れる");
        // 2 画素めの被覆率は 0.25。色の透明度 1 との積は 0.001 で、8bit の透明度は 0 に丸まる。元の色（10, 20, 30）は、そのまま残る。
        let mask = square(0.0, 0.0, 1.25, 1.0, 0.0, 2, 1);

        let filled = fill_image(&image, &mask, [255, 255, 255, 1]).expect("塗れる");

        assert_eq!(pixel(&filled, 0, 0), [255, 255, 255, 1]);
        assert_eq!(pixel(&filled, 1, 0), [10, 20, 30, 0]);
    }

    #[test]
    fn 色の透明度が0なら何も変わらない() {
        let image = patterned(8, 8);
        let mask = square(1.0, 1.0, 7.0, 7.0, 1.5, 8, 8);

        let filled = fill_image(&image, &mask, [255, 0, 0, 0]).expect("塗れる");

        assert_eq!(filled, image);
    }

    #[test]
    fn ほんの少ししか掛からない画素は元の色のまま残る() {
        let mut pixels = Vec::new();
        for value in 0..=255_u8 {
            pixels.extend_from_slice(&[value, 255 - value, value, 255]);
        }
        let image = Image::new(256, 1, pixels).expect("作れる");
        // 高さ 1 画素のうち、上の 1e-6 だけを覆う（被覆率 1e-6）。8bit では見えない量。
        let mask = square(0.0, 0.0, 256.0, 1e-6, 0.0, 256, 1);

        let filled = fill_image(&image, &mask, [255, 255, 255, 255]).expect("塗れる");

        assert_eq!(filled, image);
    }

    #[test]
    fn マスクが画像より大きくても画像の外には触らない() {
        let image = patterned(4, 3);
        let mask = square(0.0, 0.0, 10.0, 10.0, 0.0, 10, 10);

        let filled = fill_image(&image, &mask, [1, 2, 3, 255]).expect("塗れる");

        assert_eq!((filled.width(), filled.height()), (4, 3));
        assert_eq!(pixel(&filled, 3, 2), [1, 2, 3, 255]);
        assert_eq!(filled.pixels().len(), image.pixels().len());
    }

    #[test]
    fn 範囲の無いマスクは何も変えない() {
        let image = patterned(4, 3);
        let mask = square(100.0, 100.0, 110.0, 110.0, 0.0, 4, 3);

        let filled = fill_image(&image, &mask, [1, 2, 3, 255]).expect("塗れる");

        assert_eq!(filled, image);
    }

    #[test]
    // parse_color の結果は Result なので、期待する値も Ok(...) で書いて比べる。
    fn 色は_6桁と8桁の16進で読み大文字も小文字も使える() {
        assert_eq!(parse_color("#ff8000"), Ok([255, 128, 0, 255]));
        assert_eq!(parse_color("#FF800080"), Ok([255, 128, 0, 128]));
        assert_eq!(parse_color("#aBcDeF12"), Ok([171, 205, 239, 18]));
    }

    #[test]
    fn 読めない色は種類ごとの誤りになる() {
        assert_eq!(parse_color("ff8000"), Err(ColorError::NoHash));
        assert_eq!(parse_color(""), Err(ColorError::NoHash));
        assert_eq!(parse_color("#"), Err(ColorError::BadLength));
        assert_eq!(parse_color("#fff"), Err(ColorError::BadLength));
        assert_eq!(parse_color("#ff80001"), Err(ColorError::BadLength));
        assert_eq!(parse_color("#ff8000801"), Err(ColorError::BadLength));
        assert_eq!(parse_color("#gg0000"), Err(ColorError::BadDigit));
        assert_eq!(parse_color("#ff 000"), Err(ColorError::BadDigit));
        assert_eq!(parse_color("#+f0000"), Err(ColorError::BadDigit));
        assert_eq!(parse_color("#あい"), Err(ColorError::BadDigit));
    }

    #[test]
    fn 色の文字は小文字の8桁で書き出して読み戻せる() {
        let color = [171, 205, 239, 18];

        let text = format_color(color);

        assert_eq!(text, "#abcdef12");
        assert_eq!(parse_color(&text), Ok(color));
        assert_eq!(format_color([1, 171, 255, 0]), "#01abff00");
    }
}
