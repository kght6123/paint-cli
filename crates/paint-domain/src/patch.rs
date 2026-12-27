// paint patch の計算（DESIGN §4・§5）。範囲の被覆率マスクを使って、画像のほかの場所（self）か外部の画像（external）の画素を、画像に重ねる。ここは計算だけ。
// 重ね方は fill と同じ（fill.rs の composite）。強さ = マスクの値 × 元の画素の透明度。

// use は、別のモジュールの名前を取り込む。crate:: は、このクレートの先頭から。{ } で 2 つ同時に取り込む。
use crate::fill::{Rgba, composite};
// 画像の型と、画像を作れないときの誤りの型。
use crate::image::{Image, ImageError, MAX_BYTES};
// 範囲の被覆率マスク。
use crate::region::Mask;
use crate::view::{Bbox, Sampling, ViewError, ViewPlan, resample};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Place {
    pub h: u32,
    pub w: u32,
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Eq, PartialEq)]
pub enum PatchError {
    EmptyPlace,
    Image(ImageError),
    OutsidePlace,
    TooLargePlace,
    View(ViewError),
}

/// 画像のほかの場所の画素を、範囲のコピー先に重ねる。コピー元 = コピー先 + offset（整数）。
/// コピー元は、いつも重ねる前の画像から読む（コピー元とコピー先が重なっても、先に書いた画素は読まない）。
/// コピー元が画像の外の画素は、透明として扱う（強さ 0 で、触れない）。offset が (0, 0) のときは、何も変えない。
/// # Errors
/// 画像を作れないとき（元の画像と同じ大きさなので、ふつうは起きない）。
pub fn patch_self(image: &Image, mask: &Mask, offset: (i32, i32)) -> Result<Image, ImageError> {
    // 自分自身を自分に重ねても、不透明な画素は変わらないが、半透明な画素は透明度が上がってしまう。何も変えない約束にするため、offset (0, 0) は、そのまま複製する。
    if offset == (0, 0) {
        // return は、関数をここで終える。clone() は、画像の複製。Ok(...) は、成功の値。
        return Ok(image.clone());
    }

    // |x, y| ... はクロージャ（その場で書く無名関数）。外の image と offset をそのまま使える。最後の式に ; が無いので、これが関数の戻り値。
    composite(image, mask, |x, y| source_pixel(image, x, y, offset))
}

// コピー先の画素 (x, y) に重ねる、コピー元の画素。画像の外なら None。
fn source_pixel(image: &Image, x: u32, y: u32, offset: (i32, i32)) -> Option<Rgba> {
    // i64 に広げて足すので、あふれない。u32::try_from は、負の値を弾く。
    let sx = u32::try_from(i64::from(x) + i64::from(offset.0)).ok()?;
    // y も x と同じ。offset.1 は、組（タプル）の 2 つめ。
    let sy = u32::try_from(i64::from(y) + i64::from(offset.1)).ok()?;

    pixel_at(image, sx, sy)
}

fn pixel_at(image: &Image, x: u32, y: u32) -> Option<Rgba> {
    // || は「または」。幅・高さ以上なら、画像の外。
    if x >= image.width() || y >= image.height() {
        // None は「コピー元が無い」。
        return None;
    }
    // as usize は、配列の番号に使える整数への型の変換。1 画素が 4 バイトなので、画素の番号に 4 を掛ける。
    let at = (y as usize * image.width() as usize + x as usize) * 4;
    // get(a..b) は、範囲が収まれば Some(スライス)、はみ出せば None。? は、None ならその場で None を返す。
    let pixel = image.pixels().get(at..at + 4)?;

    // スライスの 4 バイトを、4 つの u8 の配列（Rgba）にして、Some で包む。
    Some([pixel[0], pixel[1], pixel[2], pixel[3]])
}

pub fn patch_external(
    image: &Image,
    mask: &Mask,
    external: &Image,
    place: Place,
) -> Result<Image, PatchError> {
    let place = check_place(place, image.width(), image.height())?;
    let plan = plan_for(external, place);
    let scaled = resample(external, &plan, Sampling::Lanczos).map_err(PatchError::View)?;

    composite(image, mask, |x, y| placed_pixel(&scaled, place, x, y)).map_err(PatchError::Image)
}

pub fn check_place(place: Place, width: u32, height: u32) -> Result<Place, PatchError> {
    let left = i64::from(place.x);
    let top = i64::from(place.y);
    let right = left + i64::from(place.w);
    let bottom = top + i64::from(place.h);
    let overlaps = right > 0 && bottom > 0 && left < i64::from(width) && top < i64::from(height);
    let bytes = Image::byte_len(place.w, place.h)
        .ok()
        .filter(|&len| len <= MAX_BYTES);

    if place.w == 0 || place.h == 0 {
        return Err(PatchError::EmptyPlace);
    }
    if bytes.is_none() {
        return Err(PatchError::TooLargePlace);
    }
    if !overlaps {
        return Err(PatchError::OutsidePlace);
    }

    Ok(place)
}

fn plan_for(external: &Image, place: Place) -> ViewPlan {
    ViewPlan {
        out_h: place.h,
        out_w: place.w,
        scale_x: f64::from(place.w) / f64::from(external.width()),
        scale_y: f64::from(place.h) / f64::from(external.height()),
        src: Bbox {
            h: external.height(),
            w: external.width(),
            x: 0,
            y: 0,
        },
    }
}

fn placed_pixel(scaled: &Image, place: Place, x: u32, y: u32) -> Option<Rgba> {
    let px = u32::try_from(i64::from(x) - i64::from(place.x)).ok()?;
    let py = u32::try_from(i64::from(y) - i64::from(place.y)).ok()?;

    pixel_at(scaled, px, py)
}

// テストのときだけコンパイルする印。
#[cfg(test)]
// tests は、テストをまとめる中のモジュール。
mod tests {
    // super は、ひとつ上（このファイル）のモジュール。
    use super::{PatchError, Place, check_place, patch_external, patch_self};
    use crate::image::Image;
    use crate::region::{Mask, Point, region_mask};
    use crate::view::{Bbox, Sampling, ViewPlan, resample};

    // 幅 w・高さ h の画像。画素ごとに色が違い、透明度は 4 つ（不透明・半透明・ほぼ透明・透明）の繰り返し。
    // [u8; 4] は、u8 が 4 つの配列。
    fn patterned(width: u32, height: u32, alphas: [u8; 4]) -> Image {
        // Vec は、後ろに足せる並び。mut は、あとで書き換える印。
        let mut pixels = Vec::new();
        // 0..n は、0 から n の手前まで。for は、順に取り出して繰り返す。
        for index in 0..(width * height) {
            // % は余り。try_from は、u8 に入りきらなければ Err。unwrap_or(0) は、Err のとき 0 にする（テストの部品なので、落とさない書き方）。
            let value = u8::try_from(index % 251).unwrap_or(0);
            // alphas[n] は、配列の n 番めの要素。
            let alpha = alphas[usize::try_from(index % 4).unwrap_or(0)];
            // extend_from_slice は、スライスの中身を後ろに足す。&[ ... ] は、4 つの値の配列を借りる。
            pixels.extend_from_slice(&[value, 255 - value, 90, alpha]);
        }
        // expect は、Err ならメッセージつきで落とす（テストの中だけで使う）。
        Image::new(width, height, pixels).expect("作れる")
    }

    // 全部不透明な画像。
    fn opaque(width: u32, height: u32) -> Image {
        // 透明度が全部 255 の画像。
        patterned(width, height, [255, 255, 255, 255])
    }

    // (x, y) の画素の 4 バイトを返す。
    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        // as usize は、番号に使える整数への型の変換。
        let at = ((y * image.width() + x) * 4) as usize;
        [
            // [at] は、番号で取り出す。
            image.pixels()[at],
            image.pixels()[at + 1],
            image.pixels()[at + 2],
            image.pixels()[at + 3],
        ]
    }

    // 左上 (x0, y0)、右下 (x1, y1) の四角形のマスク（ぼかしあり・なし）。
    fn square(x0: f64, y0: f64, x1: f64, y1: f64, feather: f64, width: u32, height: u32) -> Mask {
        // vec![ ... ] は、Vec を書く記法。Point は (f64, f64) の組。四角形の 4 つの角。
        let polygon: Vec<Point> = vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        // 多角形・ぼかし・画像の大きさから、被覆率のマスクを作る。
        region_mask(&polygon, feather, width, height).expect("作れる")
    }

    #[test]
    fn コピー元はコピー先に_offset_を足した位置の画素になる() {
        let image = opaque(10, 8);
        let mask = square(2.0, 2.0, 5.0, 4.0, 0.0, 10, 8);

        // (3, 2) は、offset の組。
        let patched = patch_self(&image, &mask, (3, 2)).expect("貼れる");

        // コピー先 (2, 2) には、(2+3, 2+2) = (5, 4) の画素が入る。
        for y in 2..4 {
            // 範囲の窓の中の x（2 から 4）。
            for x in 2..5 {
                assert_eq!(
                    pixel(&patched, x, y),
                    pixel(&image, x + 3, y + 2),
                    // assert_eq! の最後の引数は、失敗したときに出すメッセージ。{x} は、変数を埋める。
                    "({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn 負の_offset_は左上のコピー元を指す() {
        let image = opaque(10, 8);
        let mask = square(4.0, 4.0, 6.0, 6.0, 0.0, 10, 8);

        let patched = patch_self(&image, &mask, (-3, -2)).expect("貼れる");

        assert_eq!(pixel(&patched, 4, 4), pixel(&image, 1, 2));
        assert_eq!(pixel(&patched, 5, 5), pixel(&image, 2, 3));
    }

    #[test]
    fn コピー元とコピー先が重なっても重ねる前の画素から読む() {
        let image = opaque(10, 2);
        let mask = square(1.0, 0.0, 9.0, 1.0, 0.0, 10, 2);

        let patched = patch_self(&image, &mask, (-1, 0)).expect("貼れる");

        // 1 画素ずつ左へずらしてコピーする。先に書いた画素を読むと、同じ色が右へ連なる。重ねる前から読めば、元の画像が 1 画素左へずれる。
        for x in 1..9 {
            assert_eq!(pixel(&patched, x, 0), pixel(&image, x - 1, 0), "{x}");
        }
        assert_eq!(pixel(&patched, 0, 0), pixel(&image, 0, 0));
        assert_eq!(pixel(&patched, 9, 0), pixel(&image, 9, 0));
    }

    #[test]
    fn コピー元が画像の外の画素は触らない() {
        let image = opaque(6, 4);
        let mask = square(0.0, 0.0, 6.0, 4.0, 0.0, 6, 4);

        let patched = patch_self(&image, &mask, (4, 3)).expect("貼れる");

        // offset (4, 3) のコピー元は、x が 4 以上・y が 3 以上でないと画像の中に入らない。コピー先で触れるのは、x 0〜1・y 0 だけ。
        for y in 0..4 {
            for x in 0..6 {
                // && は「かつ」。コピー元が画像の中に入るか。
                let source_inside = x + 4 < 6 && y + 3 < 4;
                // if は式。値を返せるので、let にそのまま入れられる。
                let expected = if source_inside {
                    pixel(&image, x + 4, y + 3)
                } else {
                    pixel(&image, x, y)
                };
                assert_eq!(pixel(&patched, x, y), expected, "({x}, {y})");
            }
        }
        let outside = patch_self(&image, &mask, (-9, 0)).expect("貼れる");
        // Image は PartialEq を持つので、まるごと == で比べられる。
        assert_eq!(outside, image);
        // 右端のちょうど外（コピー元の x が幅と同じ）は、次の行の左端に回り込まず、触らない。offset (4, 1) では、コピー先 x が 2 と 3 のコピー元が幅の外になる。
        let edge = patch_self(&image, &mask, (4, 1)).expect("貼れる");
        assert_eq!(pixel(&edge, 2, 0), pixel(&image, 2, 0));
        assert_eq!(pixel(&edge, 3, 1), pixel(&image, 3, 1));
        // 下端のちょうど外（コピー元の y が高さと同じ）も触らない。
        let bottom = patch_self(&image, &mask, (0, 1)).expect("貼れる");
        assert_eq!(pixel(&bottom, 5, 3), pixel(&image, 5, 3));
    }

    #[test]
    fn コピー元の透明度が強さになり透明なコピー元は触れない() {
        let image = patterned(8, 2, [255, 0, 255, 0]);
        let mask = square(0.0, 0.0, 4.0, 1.0, 0.0, 8, 2);

        let patched = patch_self(&image, &mask, (4, 0)).expect("貼れる");

        // コピー先 (0, 0)・(2, 0) のコピー元 (4, 0)・(6, 0) は不透明（そのまま写る）。(1, 0)・(3, 0) のコピー元は透明（触れない）。
        assert_eq!(pixel(&patched, 0, 0), pixel(&image, 4, 0));
        assert_eq!(pixel(&patched, 2, 0), pixel(&image, 6, 0));
        assert_eq!(pixel(&patched, 1, 0), pixel(&image, 1, 0));
        assert_eq!(pixel(&patched, 3, 0), pixel(&image, 3, 0));
    }

    #[test]
    fn 半透明のコピー元は線形で混ざる() {
        // 白の不透明の 1 画素。
        let mut pixels = vec![255, 255, 255, 255];
        pixels.extend_from_slice(&[255, 0, 0, 128]);
        let image = Image::new(2, 1, pixels).expect("作れる");
        let mask = square(0.0, 0.0, 1.0, 1.0, 0.0, 2, 1);

        let patched = patch_self(&image, &mask, (1, 0)).expect("貼れる");

        // 白の上に、透明度 128 の赤。fill の例と同じ (255, 187, 187, 255)。
        assert_eq!(pixel(&patched, 0, 0), [255, 187, 187, 255]);
    }

    #[test]
    fn 範囲の外とぼかしの外の画素は_8bit_で1つも変わらない() {
        let image = patterned(40, 30, [255, 128, 1, 0]);
        let mask = square(10.0, 8.0, 22.5, 19.5, 2.0, 40, 30);
        // マスクの値を持つ窓。bounds() は Option なので、expect で取り出す。
        let bounds = mask.bounds().expect("範囲がある");

        let patched = patch_self(&image, &mask, (-7, 5)).expect("貼れる");

        // 変わった画素の数を数える変数。
        let mut changed = 0;
        for y in 0..30 {
            for x in 0..40 {
                // 窓の中か。ぼかしを含む窓の外は、1 つも変わってはいけない。
                let inside = x >= bounds.x
                    && x < bounds.x + bounds.width
                    && y >= bounds.y
                    && y < bounds.y + bounds.height;
                if !inside {
                    assert_eq!(pixel(&patched, x, y), pixel(&image, x, y), "({x}, {y})");
                } else if pixel(&patched, x, y) != pixel(&image, x, y) {
                    // += は、足して入れ直す。
                    changed += 1;
                }
            }
        }
        assert!(changed > 100, "範囲の中は貼られている: {changed}");
    }

    #[test]
    fn offset_が0_0なら半透明の画素も含めて何も変わらない() {
        let image = patterned(12, 8, [255, 128, 1, 0]);
        let mask = square(2.0, 1.0, 10.0, 7.0, 1.5, 12, 8);

        let patched = patch_self(&image, &mask, (0, 0)).expect("貼れる");

        assert_eq!(patched, image);
    }

    #[test]
    fn ぼかしの縁は元の画素とコピー元が混ざる() {
        let image = opaque(40, 24);
        let mask = square(10.0, 4.0, 30.0, 20.0, 2.0, 40, 24);

        let patched = patch_self(&image, &mask, (6, 0)).expect("貼れる");

        // 範囲の中ほど（被覆率が 1）はコピー元そのもの。縁（被覆率が 0〜1 の間）は、元の画素とコピー元の間の色になる。
        assert_eq!(pixel(&patched, 20, 12), pixel(&image, 26, 12));
        let edge = pixel(&patched, 9, 12);
        // assert_ne! は、2 つが違うことを確かめる。
        assert_ne!(edge, pixel(&image, 9, 12));
        assert_ne!(edge, pixel(&image, 15, 12));
        // 範囲からぼかしの半径（6）より遠い画素は、元のまま。
        assert_eq!(pixel(&patched, 2, 12), pixel(&image, 2, 12));
    }

    fn external_image(width: u32, height: u32, alpha: u8) -> Image {
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                pixels.extend_from_slice(&[
                    u8::try_from(x * 40 % 256).unwrap_or(0),
                    u8::try_from(y * 40 % 256).unwrap_or(0),
                    200,
                    alpha,
                ]);
            }
        }
        Image::new(width, height, pixels).expect("作れる")
    }

    fn scaled(external: &Image, w: u32, h: u32) -> Image {
        let plan = ViewPlan {
            out_h: h,
            out_w: w,
            scale_x: f64::from(w) / f64::from(external.width()),
            scale_y: f64::from(h) / f64::from(external.height()),
            src: Bbox {
                h: external.height(),
                w: external.width(),
                x: 0,
                y: 0,
            },
        };
        resample(external, &plan, Sampling::Lanczos).expect("作れる")
    }

    #[test]
    fn 同じ大きさの_place_は外部の画素がそのまま入り_place_の外は触らない() {
        let image = opaque(20, 12);
        let mask = square(0.0, 0.0, 20.0, 12.0, 0.0, 20, 12);
        let external = external_image(5, 4, 255);
        let place = Place {
            h: 4,
            w: 5,
            x: 6,
            y: 3,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        for y in 0..12 {
            for x in 0..20 {
                let inside = (6..11).contains(&x) && (3..7).contains(&y);
                let expected = if inside {
                    pixel(&external, x - 6, y - 3)
                } else {
                    pixel(&image, x, y)
                };
                assert_eq!(pixel(&patched, x, y), expected, "({x}, {y})");
            }
        }
    }

    #[test]
    fn 拡大と縮小は_resample_の_lanczos_と同じ画素になる() {
        let image = opaque(20, 12);
        let mask = square(0.0, 0.0, 20.0, 12.0, 0.0, 20, 12);
        let external = external_image(5, 4, 255);

        for (w, h) in [(10, 8), (3, 2)] {
            let place = Place { h, w, x: 4, y: 2 };

            let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

            let expected = scaled(&external, w, h);
            for y in 0..h {
                for x in 0..w {
                    assert_eq!(
                        pixel(&patched, 4 + x, 2 + y),
                        pixel(&expected, x, y),
                        "{w}x{h} ({x}, {y})"
                    );
                }
            }
        }
    }

    #[test]
    fn 外部の画素の透明度が強さになり透明な画素は触れない() {
        let image = opaque(6, 2);
        let mask = square(0.0, 0.0, 6.0, 2.0, 0.0, 6, 2);
        let external = Image::new(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 0]).expect("作れる");
        let place = Place {
            h: 1,
            w: 2,
            x: 1,
            y: 0,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        assert_eq!(pixel(&patched, 1, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&patched, 2, 0), pixel(&image, 2, 0));
    }

    #[test]
    fn 半透明の外部の画素は線形で混ざる() {
        let image = Image::new(1, 1, vec![255, 255, 255, 255]).expect("作れる");
        let mask = square(0.0, 0.0, 1.0, 1.0, 0.0, 1, 1);
        let external = Image::new(1, 1, vec![255, 0, 0, 128]).expect("作れる");
        let place = Place {
            h: 1,
            w: 1,
            x: 0,
            y: 0,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        assert_eq!(pixel(&patched, 0, 0), [255, 187, 187, 255]);
    }

    #[test]
    fn 画像からはみ出す_place_は画像の中の部分だけ貼る() {
        let image = opaque(8, 6);
        let mask = square(0.0, 0.0, 8.0, 6.0, 0.0, 8, 6);
        let external = external_image(5, 4, 255);
        let place = Place {
            h: 4,
            w: 5,
            x: -3,
            y: -2,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        assert_eq!(pixel(&patched, 0, 0), pixel(&external, 3, 2));
        assert_eq!(pixel(&patched, 1, 1), pixel(&external, 4, 3));
        assert_eq!(pixel(&patched, 2, 0), pixel(&image, 2, 0));
        assert_eq!(pixel(&patched, 0, 2), pixel(&image, 0, 2));
    }

    #[test]
    fn 範囲の外とぼかしの外の画素は_place_の中でも_8bit_で1つも変わらない() {
        let image = patterned(40, 30, [255, 128, 1, 0]);
        let mask = square(10.0, 8.0, 22.5, 19.5, 2.0, 40, 30);
        let bounds = mask.bounds().expect("範囲がある");
        let external = external_image(7, 5, 255);
        let place = Place {
            h: 26,
            w: 36,
            x: 2,
            y: 2,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        let mut changed = 0;
        for y in 0..30 {
            for x in 0..40 {
                let inside = x >= bounds.x
                    && x < bounds.x + bounds.width
                    && y >= bounds.y
                    && y < bounds.y + bounds.height;
                if !inside {
                    assert_eq!(pixel(&patched, x, y), pixel(&image, x, y), "({x}, {y})");
                } else if pixel(&patched, x, y) != pixel(&image, x, y) {
                    changed += 1;
                }
            }
        }
        assert!(changed > 100, "範囲の中は貼られている: {changed}");
    }

    #[test]
    fn ぼかしの縁は元の画素と外部の画素が混ざる() {
        let image = opaque(40, 24);
        let mask = square(10.0, 4.0, 30.0, 20.0, 2.0, 40, 24);
        let external = external_image(40, 24, 255);
        let place = Place {
            h: 24,
            w: 40,
            x: 0,
            y: 0,
        };

        let patched = patch_external(&image, &mask, &external, place).expect("貼れる");

        let edge = pixel(&patched, 9, 12);
        assert_ne!(edge, pixel(&image, 9, 12));
        assert_ne!(edge, pixel(&external, 9, 12));
    }

    #[test]
    fn place_が画像と重ならなければ貼れない() {
        let image = opaque(8, 6);
        let mask = square(0.0, 0.0, 8.0, 6.0, 0.0, 8, 6);
        let external = external_image(2, 2, 255);

        for (x, y) in [(8, 0), (0, 6), (-4, 0), (0, -4), (100, 100)] {
            let place = Place { h: 4, w: 4, x, y };

            let result = patch_external(&image, &mask, &external, place);

            assert_eq!(result, Err(PatchError::OutsidePlace), "({x}, {y})");
        }
    }

    #[test]
    fn check_place_は幅高さ_0_と重ならない_place_と大きすぎる_place_を断る() {
        let at = |w, h, x, y| check_place(Place { h, w, x, y }, 8, 6);

        assert_eq!(at(0, 3, 0, 0), Err(PatchError::EmptyPlace));
        assert_eq!(at(3, 0, 0, 0), Err(PatchError::EmptyPlace));
        assert!(at(1, 1, 7, 5).is_ok());
        assert!(at(1, 1, 0, 0).is_ok());
        assert!(at(4, 4, -3, -3).is_ok());
        assert_eq!(at(1, 1, 8, 0), Err(PatchError::OutsidePlace));
        assert_eq!(at(1, 1, 0, 6), Err(PatchError::OutsidePlace));
        assert_eq!(at(4, 4, -4, 0), Err(PatchError::OutsidePlace));
        assert_eq!(at(4, 4, 0, -4), Err(PatchError::OutsidePlace));
        assert_eq!(at(16_385, 8_192, 0, 0), Err(PatchError::TooLargePlace));
        assert_eq!(at(u32::MAX, u32::MAX, 0, 0), Err(PatchError::TooLargePlace));
        assert!(at(16_384, 8_192, 0, 0).is_ok());
    }
}
