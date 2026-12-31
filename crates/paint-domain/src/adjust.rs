// 色の計算の結果を、範囲の濃さで元の絵に混ぜて、8bit に丸める（できあがり = 元 + (計算した色 − 元) × 範囲の濃さ）。
// 色の計算（hdr.rs など）とは別にしてあるので、調整レイヤーを足すときも、計算はそのまま使える。
use crate::color::{linear_table, linear_to_srgb};
use crate::image::{Image, ImageError};
use crate::region::Mask;

// colors は画素ごとのリニア RGB（絵と同じ並び）。density が None なら、どの画素の濃さも 1。
// 透明度は変えない。透明度 0 の画素と、濃さが 0 の画素は、元のバイトのまま。f32 リニアで混ぜて、最後に 1 回だけ 8bit にする。
pub fn mix_colors(
    image: &Image,
    colors: &[[f32; 3]],
    density: Option<&Mask>,
) -> Result<Image, ImageError> {
    let width = image.width() as usize;
    let table = linear_table();
    if colors.len() * 4 != image.pixels().len() {
        return Err(ImageError::LengthMismatch);
    }
    let pixels = image
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(colors)
        .enumerate()
        .flat_map(|(index, (pixel, color))| {
            let share = density.map_or(1.0, |mask| {
                mask.get((index % width) as u32, (index / width) as u32) as f32
            });
            if pixel[3] == 0 || share <= 0.0 {
                return [pixel[0], pixel[1], pixel[2], pixel[3]];
            }
            let share = share.min(1.0);
            let mixed = [0, 1, 2].map(|k| {
                let before = table[usize::from(pixel[k])];

                linear_to_srgb(before + (color[k] - before) * share)
            });

            [mixed[0], mixed[1], mixed[2], pixel[3]]
        })
        .collect();

    Image::new(image.width(), image.height(), pixels)
}

#[cfg(test)]
mod tests {
    use super::mix_colors;
    use crate::image::{Image, ImageError};
    use crate::region::{Mask, coverage_mask};

    const WIDTH: u32 = 8;
    const HEIGHT: u32 = 6;

    fn picture() -> Image {
        let pixels = (0..WIDTH * HEIGHT)
            .flat_map(|i| {
                let alpha = if i % 5 == 0 {
                    0
                } else {
                    255 - (i % 3) as u8 * 40
                };
                [(i * 5) as u8, (i * 11) as u8, (i * 3 + 40) as u8, alpha]
            })
            .collect();
        Image::new(WIDTH, HEIGHT, pixels).expect("作れる")
    }

    fn white() -> Vec<[f32; 3]> {
        vec![[1.0; 3]; (WIDTH * HEIGHT) as usize]
    }

    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * WIDTH + x) * 4) as usize;
        let p = image.pixels();
        [p[at], p[at + 1], p[at + 2], p[at + 3]]
    }

    fn left_half() -> Mask {
        coverage_mask(
            &[(0.0, 0.0), (4.0, 0.0), (4.0, 6.0), (0.0, 6.0)],
            WIDTH,
            HEIGHT,
        )
        .expect("作れる")
    }

    #[test]
    fn 濃さが1なら計算した色になり透明度は変わらない() {
        let before = picture();

        let after = mix_colors(&before, &white(), None).expect("混ぜられる");

        for (x, y) in [(1, 0), (3, 2), (7, 5)] {
            let (b, a) = (pixel(&before, x, y), pixel(&after, x, y));
            assert_eq!(a[..3], [255, 255, 255], "({x}, {y})");
            assert_eq!(a[3], b[3]);
        }
    }

    #[test]
    fn 透明度0の画素と濃さ0の画素は元のバイトのまま() {
        let before = picture();

        let after = mix_colors(&before, &white(), Some(&left_half())).expect("混ぜられる");

        assert_eq!(pixel(&before, 0, 0)[3], 0);
        assert_eq!(pixel(&after, 0, 0), pixel(&before, 0, 0));
        for y in 0..HEIGHT {
            for x in 4..WIDTH {
                assert_eq!(pixel(&after, x, y), pixel(&before, x, y), "({x}, {y})");
            }
        }
        assert_eq!(pixel(&after, 1, 0)[..3], [255, 255, 255]);
    }

    #[test]
    fn 濃さが半分なら元と計算した色のリニアの真ん中になる() {
        let black = Image::new(
            WIDTH,
            HEIGHT,
            [0, 0, 0, 255].repeat((WIDTH * HEIGHT) as usize),
        )
        .expect("作れる");
        let half = coverage_mask(
            &[(0.0, 0.0), (0.5, 0.0), (0.5, 6.0), (0.0, 6.0)],
            WIDTH,
            HEIGHT,
        )
        .expect("作れる");

        let after = mix_colors(&black, &white(), Some(&half)).expect("混ぜられる");

        assert_eq!(pixel(&after, 0, 1), [188, 188, 188, 255]);
        assert_eq!(pixel(&after, 1, 1), [0, 0, 0, 255]);
    }

    #[test]
    fn 色の数が画素の数と合わなければ作れない() {
        let result = mix_colors(&picture(), &[[1.0; 3]; 3], None);

        assert_eq!(result, Err(ImageError::LengthMismatch));
    }
}
