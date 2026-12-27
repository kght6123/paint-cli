use crate::image::{Image, ImageError, MAX_BYTES};
use crate::region::Bounds;

const RED: [u8; 4] = [255, 0, 0, 255];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diff {
    pub bbox: Option<Bounds>,
    pub canvas_height: u32,
    pub canvas_width: u32,
    pub changed_pixels: u64,
    pub images: DiffImages,
    pub max_channel_diff: [u8; 4],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffImages {
    pub absdiff: Image,
    pub after: Image,
    pub before: Image,
    pub bbox: Image,
}

struct Scan {
    changed: u64,
    extent: Option<[u32; 4]>,
    max: [u8; 4],
}

/// 2 枚の画像を比べる。
/// # Errors
/// 台紙の大きさが、画像として作れない（数えられないほど大きい、または上限 `MAX_BYTES` を超える）とき。
pub fn compare(before: &Image, after: &Image) -> Result<Diff, ImageError> {
    let width = before.width().max(after.width());
    let height = before.height().max(after.height());
    let bytes = ensure_canvas(width, height)?;
    let before_pixels = place(before, width, bytes);
    let after_pixels = place(after, width, bytes);
    let scan = scan(&before_pixels, &after_pixels, width);
    let bbox = scan.extent.map(bounds);
    let outlined = outline(&after_pixels, width, bbox);
    let absdiff = absolute_difference(&before_pixels, &after_pixels);

    Ok(Diff {
        bbox,
        canvas_height: height,
        canvas_width: width,
        changed_pixels: scan.changed,
        images: DiffImages {
            absdiff: Image::new(width, height, absdiff)?,
            after: Image::new(width, height, after_pixels)?,
            before: Image::new(width, height, before_pixels)?,
            bbox: Image::new(width, height, outlined)?,
        },
        max_channel_diff: scan.max,
    })
}

fn bounds(extent: [u32; 4]) -> Bounds {
    let [left, top, right, bottom] = extent;

    Bounds {
        height: bottom - top + 1,
        width: right - left + 1,
        x: left,
        y: top,
    }
}

fn ensure_canvas(width: u32, height: u32) -> Result<usize, ImageError> {
    let bytes = Image::byte_len(width, height)?;
    if bytes > MAX_BYTES {
        return Err(ImageError::TooLarge);
    }
    Ok(bytes)
}

fn place(image: &Image, width: u32, bytes: usize) -> Vec<u8> {
    let mut canvas = vec![0_u8; bytes];
    let canvas_row = row_bytes(width);
    let image_row = row_bytes(image.width());
    for (target, source) in canvas
        .chunks_mut(canvas_row)
        .zip(image.pixels().chunks_exact(image_row))
    {
        target[..image_row].copy_from_slice(source);
    }
    canvas
}

fn row_bytes(width: u32) -> usize {
    usize::try_from(width).map_or(usize::MAX, |count| count.saturating_mul(4))
}

fn pixels_of(bytes: &[u8]) -> &[[u8; 4]] {
    bytes.as_chunks::<4>().0
}

fn absolute_difference(before: &[u8], after: &[u8]) -> Vec<u8> {
    pixels_of(before)
        .iter()
        .zip(pixels_of(after))
        .flat_map(|(left, right)| {
            [
                left[0].abs_diff(right[0]),
                left[1].abs_diff(right[1]),
                left[2].abs_diff(right[2]),
                255,
            ]
        })
        .collect()
}

fn outline(after: &[u8], width: u32, bbox: Option<Bounds>) -> Vec<u8> {
    let mut pixels = after.to_vec();
    if let Some(area) = bbox {
        let right = area.x + area.width - 1;
        let bottom = area.y + area.height - 1;
        for x in area.x..=right {
            paint(&mut pixels, width, x, area.y);
            paint(&mut pixels, width, x, bottom);
        }
        for y in area.y..=bottom {
            paint(&mut pixels, width, area.x, y);
            paint(&mut pixels, width, right, y);
        }
    }
    pixels
}

fn paint(pixels: &mut [u8], width: u32, x: u32, y: u32) {
    let at = (usize::try_from(y).unwrap_or(0) * usize::try_from(width).unwrap_or(0)
        + usize::try_from(x).unwrap_or(0))
        * 4;
    pixels[at..at + 4].copy_from_slice(&RED);
}

fn scan(before: &[u8], after: &[u8], width: u32) -> Scan {
    let start = Scan {
        changed: 0,
        extent: None,
        max: [0; 4],
    };
    pixels_of(before)
        .iter()
        .zip(pixels_of(after))
        .enumerate()
        .fold(start, |scan, (index, (left, right))| {
            let diff = [
                left[0].abs_diff(right[0]),
                left[1].abs_diff(right[1]),
                left[2].abs_diff(right[2]),
                left[3].abs_diff(right[3]),
            ];
            if diff == [0; 4] {
                return scan;
            }
            let column = u32::try_from(index % usize::try_from(width).unwrap_or(1)).unwrap_or(0);
            let row = u32::try_from(index / usize::try_from(width).unwrap_or(1)).unwrap_or(0);
            Scan {
                changed: scan.changed + 1,
                extent: Some(grow(scan.extent, column, row)),
                max: [
                    scan.max[0].max(diff[0]),
                    scan.max[1].max(diff[1]),
                    scan.max[2].max(diff[2]),
                    scan.max[3].max(diff[3]),
                ],
            }
        })
}

fn grow(extent: Option<[u32; 4]>, column: u32, row: u32) -> [u32; 4] {
    extent.map_or([column, row, column, row], |[left, top, right, bottom]| {
        [
            left.min(column),
            top.min(row),
            right.max(column),
            bottom.max(row),
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::{Bounds, compare};
    use crate::image::{Image, ImageError};

    fn flat(width: u32, height: u32, color: [u8; 4]) -> Image {
        let pixels = (0..width * height).flat_map(|_| color).collect();
        Image::new(width, height, pixels).unwrap()
    }

    fn with_pixel(image: &Image, x: u32, y: u32, color: [u8; 4]) -> Image {
        let mut pixels = image.pixels().to_vec();
        let at = ((y * image.width() + x) * 4) as usize;
        pixels[at..at + 4].copy_from_slice(&color);
        Image::new(image.width(), image.height(), pixels).unwrap()
    }

    fn pixel_at(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * image.width() + x) * 4) as usize;
        image.pixels()[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn 同じ画像なら変わった画素は無く_bbox_も無く_差の最大は全部_0() {
        let image = flat(3, 2, [10, 20, 30, 255]);

        let diff = compare(&image, &image).unwrap();

        assert_eq!(diff.changed_pixels, 0);
        assert_eq!(diff.bbox, None);
        assert_eq!(diff.max_channel_diff, [0; 4]);
        assert_eq!(diff.images.bbox, image);
        assert_eq!(diff.images.absdiff.pixels(), &[0, 0, 0, 255].repeat(6));
    }

    #[test]
    fn 画素が離れて2つ変われば_bbox_は両方を含む最小の長方形で_数と最大の差も合う() {
        let before = flat(5, 4, [100, 100, 100, 255]);
        let middle = with_pixel(&before, 1, 1, [110, 100, 100, 255]);
        let after = with_pixel(&middle, 3, 2, [100, 60, 100, 255]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!(diff.changed_pixels, 2);
        assert_eq!(
            diff.bbox,
            Some(Bounds {
                height: 2,
                width: 3,
                x: 1,
                y: 1
            })
        );
        assert_eq!(diff.max_channel_diff, [10, 40, 0, 0]);
    }

    #[test]
    fn 透明度だけの違いも変わった画素として数える() {
        let before = flat(2, 1, [10, 10, 10, 255]);
        let after = with_pixel(&before, 0, 0, [10, 10, 10, 200]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!(diff.changed_pixels, 1);
        assert_eq!(diff.max_channel_diff, [0, 0, 0, 55]);
        assert_eq!(pixel_at(&diff.images.absdiff, 0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn absdiff_は赤緑青が差の絶対値で_透明度は_255_に固定される() {
        let before = flat(1, 1, [200, 10, 90, 255]);
        let after = flat(1, 1, [50, 40, 90, 0]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!(pixel_at(&diff.images.absdiff, 0, 0), [150, 30, 0, 255]);
    }

    #[test]
    fn bbox_の画像は_after_に変わった範囲の外周だけ赤い枠を描く() {
        let before = flat(5, 5, [0, 0, 0, 255]);
        let middle = with_pixel(&before, 1, 1, [9, 9, 9, 255]);
        let after = with_pixel(&middle, 3, 3, [9, 9, 9, 255]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!(
            diff.bbox,
            Some(Bounds {
                height: 3,
                width: 3,
                x: 1,
                y: 1
            })
        );
        assert_eq!(pixel_at(&diff.images.bbox, 1, 1), [255, 0, 0, 255]);
        assert_eq!(pixel_at(&diff.images.bbox, 2, 1), [255, 0, 0, 255]);
        assert_eq!(pixel_at(&diff.images.bbox, 3, 3), [255, 0, 0, 255]);
        assert_eq!(pixel_at(&diff.images.bbox, 2, 2), [0, 0, 0, 255]);
        assert_eq!(pixel_at(&diff.images.bbox, 0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel_at(&diff.images.after, 1, 1), [9, 9, 9, 255]);
    }

    #[test]
    fn 大きさが違えば台紙は幅も高さも大きいほうで_画像の外は透明として比べる() {
        let before = flat(2, 1, [255, 255, 255, 255]);
        let after = flat(3, 2, [255, 255, 255, 255]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!((diff.canvas_width, diff.canvas_height), (3, 2));
        assert_eq!(diff.changed_pixels, 4);
        assert_eq!(
            diff.bbox,
            Some(Bounds {
                height: 2,
                width: 3,
                x: 0,
                y: 0
            })
        );
        assert_eq!(pixel_at(&diff.images.before, 2, 0), [0, 0, 0, 0]);
        assert_eq!(pixel_at(&diff.images.before, 0, 0), [255, 255, 255, 255]);
        assert_eq!(diff.max_channel_diff, [255, 255, 255, 255]);
    }

    #[test]
    fn 画像の外の透明どうしは変わらない() {
        let before = flat(1, 1, [7, 7, 7, 255]);
        let after = with_pixel(&flat(3, 3, [0, 0, 0, 0]), 0, 0, [7, 7, 7, 255]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!(diff.changed_pixels, 0);
        assert_eq!(diff.bbox, None);
    }

    #[test]
    fn 出す四枚の画像は台紙と同じ大きさになる() {
        let before = flat(2, 3, [1, 2, 3, 4]);
        let after = flat(4, 1, [1, 2, 3, 4]);

        let diff = compare(&before, &after).unwrap();

        for image in [
            &diff.images.absdiff,
            &diff.images.after,
            &diff.images.before,
            &diff.images.bbox,
        ] {
            assert_eq!((image.width(), image.height()), (4, 3));
        }
    }

    #[test]
    fn 台紙が大きすぎれば_画素列を確保する前に_too_large_で断る() {
        let wide = Image::new(40_000, 1, vec![0; 160_000]).unwrap();
        let tall = Image::new(1, 40_000, vec![0; 160_000]).unwrap();

        let result = compare(&wide, &tall);

        assert_eq!(result.unwrap_err(), ImageError::TooLarge);
    }
}
