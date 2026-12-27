use crate::fill::{Rgba, composite};
use crate::image::{Image, ImageError};
use crate::region::Mask;

/// 画像のほかの場所の画素を、範囲のコピー先に重ねる。コピー元 = コピー先 + offset（整数）。
/// コピー元は、いつも重ねる前の画像から読む（コピー元とコピー先が重なっても、先に書いた画素は読まない）。
/// コピー元が画像の外の画素は、透明として扱う（強さ 0 で、触れない）。offset が (0, 0) のときは、何も変えない。
/// # Errors
/// 画像を作れないとき（元の画像と同じ大きさなので、ふつうは起きない）。
pub fn patch_self(image: &Image, mask: &Mask, offset: (i32, i32)) -> Result<Image, ImageError> {
    if offset == (0, 0) {
        return Ok(image.clone());
    }

    composite(image, mask, |x, y| source_pixel(image, x, y, offset))
}

fn source_pixel(image: &Image, x: u32, y: u32, offset: (i32, i32)) -> Option<Rgba> {
    let sx = u32::try_from(i64::from(x) + i64::from(offset.0)).ok()?;
    let sy = u32::try_from(i64::from(y) + i64::from(offset.1)).ok()?;
    if sx >= image.width() || sy >= image.height() {
        return None;
    }
    let at = (sy as usize * image.width() as usize + sx as usize) * 4;
    let pixel = image.pixels().get(at..at + 4)?;

    Some([pixel[0], pixel[1], pixel[2], pixel[3]])
}

#[cfg(test)]
mod tests {
    use super::patch_self;
    use crate::image::Image;
    use crate::region::{Mask, Point, region_mask};

    fn patterned(width: u32, height: u32, alphas: [u8; 4]) -> Image {
        let mut pixels = Vec::new();
        for index in 0..(width * height) {
            let value = u8::try_from(index % 251).unwrap_or(0);
            let alpha = alphas[usize::try_from(index % 4).unwrap_or(0)];
            pixels.extend_from_slice(&[value, 255 - value, 90, alpha]);
        }
        Image::new(width, height, pixels).expect("作れる")
    }

    fn opaque(width: u32, height: u32) -> Image {
        patterned(width, height, [255, 255, 255, 255])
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
    fn コピー元はコピー先に_offset_を足した位置の画素になる() {
        let image = opaque(10, 8);
        let mask = square(2.0, 2.0, 5.0, 4.0, 0.0, 10, 8);

        let patched = patch_self(&image, &mask, (3, 2)).expect("貼れる");

        for y in 2..4 {
            for x in 2..5 {
                assert_eq!(
                    pixel(&patched, x, y),
                    pixel(&image, x + 3, y + 2),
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

        for y in 0..4 {
            for x in 0..6 {
                let source_inside = x + 4 < 6 && y + 3 < 4;
                let expected = if source_inside {
                    pixel(&image, x + 4, y + 3)
                } else {
                    pixel(&image, x, y)
                };
                assert_eq!(pixel(&patched, x, y), expected, "({x}, {y})");
            }
        }
        let outside = patch_self(&image, &mask, (-9, 0)).expect("貼れる");
        assert_eq!(outside, image);
        let edge = patch_self(&image, &mask, (4, 1)).expect("貼れる");
        assert_eq!(pixel(&edge, 2, 0), pixel(&image, 2, 0));
        assert_eq!(pixel(&edge, 3, 1), pixel(&image, 3, 1));
        let bottom = patch_self(&image, &mask, (0, 1)).expect("貼れる");
        assert_eq!(pixel(&bottom, 5, 3), pixel(&image, 5, 3));
    }

    #[test]
    fn コピー元の透明度が強さになり透明なコピー元は触れない() {
        let image = patterned(8, 2, [255, 0, 255, 0]);
        let mask = square(0.0, 0.0, 4.0, 1.0, 0.0, 8, 2);

        let patched = patch_self(&image, &mask, (4, 0)).expect("貼れる");

        assert_eq!(pixel(&patched, 0, 0), pixel(&image, 4, 0));
        assert_eq!(pixel(&patched, 2, 0), pixel(&image, 6, 0));
        assert_eq!(pixel(&patched, 1, 0), pixel(&image, 1, 0));
        assert_eq!(pixel(&patched, 3, 0), pixel(&image, 3, 0));
    }

    #[test]
    fn 半透明のコピー元は線形で混ざる() {
        let mut pixels = vec![255, 255, 255, 255];
        pixels.extend_from_slice(&[255, 0, 0, 128]);
        let image = Image::new(2, 1, pixels).expect("作れる");
        let mask = square(0.0, 0.0, 1.0, 1.0, 0.0, 2, 1);

        let patched = patch_self(&image, &mask, (1, 0)).expect("貼れる");

        assert_eq!(pixel(&patched, 0, 0), [255, 187, 187, 255]);
    }

    #[test]
    fn 範囲の外とぼかしの外の画素は_8bit_で1つも変わらない() {
        let image = patterned(40, 30, [255, 128, 1, 0]);
        let mask = square(10.0, 8.0, 22.5, 19.5, 2.0, 40, 30);
        let bounds = mask.bounds().expect("範囲がある");

        let patched = patch_self(&image, &mask, (-7, 5)).expect("貼れる");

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

        assert_eq!(pixel(&patched, 20, 12), pixel(&image, 26, 12));
        let edge = pixel(&patched, 9, 12);
        assert_ne!(edge, pixel(&image, 9, 12));
        assert_ne!(edge, pixel(&image, 15, 12));
        assert_eq!(pixel(&patched, 2, 12), pixel(&image, 2, 12));
    }
}
