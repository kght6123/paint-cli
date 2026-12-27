use crate::color::{linear_table, linear_to_srgb};
use crate::image::{Image, ImageError};
use crate::region::Mask;

pub type Rgba = [u8; 4];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorError {
    BadDigit,
    BadLength,
    NoHash,
}

/// 色を `#rrggbb`（不透明）か `#rrggbbaa` で書いた文字から読む。16 進の数字は大文字でも小文字でもよい。先頭の `#` は必須。
/// # Errors
/// `#` が無いとき、桁の数が 6 でも 8 でもないとき、16 進の数字でない文字があるとき。
pub fn parse_color(text: &str) -> Result<Rgba, ColorError> {
    let digits = text.strip_prefix('#').ok_or(ColorError::NoHash)?;
    if digits.len() != 6 && digits.len() != 8 {
        return Err(ColorError::BadLength);
    }
    let mut color = [255; 4];
    for (slot, pair) in color.iter_mut().zip(digits.as_bytes().chunks(2)) {
        *slot = hex_pair(pair).ok_or(ColorError::BadDigit)?;
    }

    Ok(color)
}

/// 色を、小文字の `#rrggbbaa` にする。ログには、いつもこの形で書く。
#[must_use]
pub fn format_color(color: Rgba) -> String {
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        color[0], color[1], color[2], color[3]
    )
}

/// 画像のうち、マスクが 0 でない画素に、色を重ねる（source-over）。重ねる強さは、マスクの値 × 色の透明度。
/// 計算は線形の f32（premultiplied）で、確定は sRGB 8bit の straight alpha。マスクが 0 の画素と、色の透明度が 0 の画素は、バイトを 1 つも変えない。
/// # Errors
/// 画像を作れないとき（元の画像と同じ大きさなので、ふつうは起きない）。
pub fn fill_image(image: &Image, mask: &Mask, color: Rgba) -> Result<Image, ImageError> {
    let table = linear_table();
    let paint = [
        table[usize::from(color[0])],
        table[usize::from(color[1])],
        table[usize::from(color[2])],
    ];
    let strength = f64::from(color[3]) / 255.0;
    let width = image.width();
    let mut pixels = image.pixels().to_vec();

    if let Some(bounds) = mask.bounds() {
        let right = bounds.x.saturating_add(bounds.width).min(width);
        let bottom = bounds.y.saturating_add(bounds.height).min(image.height());
        for y in bounds.y..bottom {
            for x in bounds.x..right {
                let weight = (mask.get(x, y) * strength) as f32;
                if weight > 0.0 {
                    let at = (y as usize * width as usize + x as usize) * 4;
                    let blended = blend(&pixels[at..at + 4], paint, weight, &table);
                    pixels[at..at + 4].copy_from_slice(&blended);
                }
            }
        }
    }

    Image::new(width, image.height(), pixels)
}

fn hex_pair(pair: &[u8]) -> Option<u8> {
    let high = char::from(*pair.first()?).to_digit(16)?;
    let low = char::from(*pair.get(1)?).to_digit(16)?;
    u8::try_from(high * 16 + low).ok()
}

fn blend(dst: &[u8], paint: [f32; 3], weight: f32, table: &[f32; 256]) -> [u8; 4] {
    let dst_alpha = f32::from(dst[3]) / 255.0;
    let keep = 1.0 - weight;
    let alpha = (weight + dst_alpha * keep).clamp(0.0, 1.0);
    let alpha8 = (alpha * 255.0).round() as u8;
    if alpha8 == 0 {
        return [0, 0, 0, 0];
    }
    let channel = |index: usize| {
        let mixed = paint[index] * weight + table[usize::from(dst[index])] * dst_alpha * keep;
        linear_to_srgb((mixed / alpha).clamp(0.0, 1.0))
    };

    [channel(0), channel(1), channel(2), alpha8]
}

#[cfg(test)]
mod tests {
    use super::{ColorError, fill_image, format_color, parse_color};
    use crate::image::Image;
    use crate::region::{Mask, Point, region_mask};

    fn patterned(width: u32, height: u32) -> Image {
        let mut pixels = Vec::new();
        for index in 0..(width * height) {
            let value = u8::try_from(index % 251).unwrap_or(0);
            let alpha = [255, 128, 1, 0][usize::try_from(index % 4).unwrap_or(0)];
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

    fn square(x0: f64, y0: f64, x1: f64, y1: f64, feather: f64, width: u32, height: u32) -> Mask {
        let polygon: Vec<Point> = vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        region_mask(&polygon, feather, width, height).expect("作れる")
    }

    #[test]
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

        assert_eq!(pixel(&filled, 0, 0), [255, 187, 187, 255]);
        assert_eq!(pixel(&filled, 1, 0), [255, 0, 0, 128]);
    }

    #[test]
    fn 半透明の下の色も透明度で重みづけして混ぜる() {
        let image = Image::new(1, 1, vec![100, 100, 100, 128]).expect("作れる");
        let mask = square(0.0, 0.0, 1.0, 1.0, 0.0, 1, 1);

        let filled = fill_image(&image, &mask, [255, 255, 255, 128]).expect("塗れる");

        assert_eq!(pixel(&filled, 0, 0), [219, 219, 219, 192]);
    }

    #[test]
    fn 被覆率が4分の1の画素は線形で4分の1だけ混ざる() {
        let image = Image::new(2, 1, vec![0, 0, 0, 255, 0, 0, 0, 255]).expect("作れる");
        let mask = square(0.0, 0.0, 1.25, 1.0, 0.0, 2, 1);

        let filled = fill_image(&image, &mask, [255, 255, 255, 255]).expect("塗れる");

        assert_eq!(pixel(&filled, 0, 0), [255, 255, 255, 255]);
        assert_eq!(pixel(&filled, 1, 0), [137, 137, 137, 255]);
    }

    #[test]
    fn 重ねたあとの透明度が0に丸められる画素は色も0にそろう() {
        let image = Image::new(2, 1, vec![10, 20, 30, 0, 10, 20, 30, 0]).expect("作れる");
        let mask = square(0.0, 0.0, 1.25, 1.0, 0.0, 2, 1);

        let filled = fill_image(&image, &mask, [255, 255, 255, 1]).expect("塗れる");

        assert_eq!(pixel(&filled, 0, 0), [255, 255, 255, 1]);
        assert_eq!(pixel(&filled, 1, 0), [0, 0, 0, 0]);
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
