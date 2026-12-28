// EXIF の Orientation（向き 1〜8）を画素に反映する計算（DESIGN §4）。ここは計算だけで、EXIF の読み取りは paint-infra が受け持つ。
use crate::image::{Image, ImageError};

// 向き。名前は「見えている絵を正しい向きにするために、画素へ何をするか」。値 1〜8 は EXIF の Orientation と同じ順。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Orientation {
    MirrorHorizontal,
    MirrorVertical,
    Normal,
    Rotate180,
    Rotate270,
    Rotate90,
    Transpose,
    Transverse,
}

impl Orientation {
    /// 直した画像。向きが 5〜8 のときは、幅と高さが入れ替わる。
    /// # Errors
    /// 画像を作れないとき（幅×高さが大きすぎて数えられない場合。読み込みの上限の内側では起きない）。
    pub fn apply(self, image: &Image) -> Result<Image, ImageError> {
        let (width, height) = (image.width(), image.height());
        let swaps = matches!(
            self,
            Self::Transpose | Self::Rotate90 | Self::Transverse | Self::Rotate270
        );
        let (out_width, out_height) = if swaps {
            (height, width)
        } else {
            (width, height)
        };
        let columns = width as usize;
        let mut pixels = Vec::with_capacity(image.pixels().len());

        for y in 0..out_height {
            for x in 0..out_width {
                let (from_x, from_y) = self.source(x, y, (width, height));
                let start = (from_y as usize * columns + from_x as usize) * 4;
                pixels.extend_from_slice(&image.pixels()[start..start + 4]);
            }
        }

        Image::new(out_width, out_height, pixels)
    }

    /// EXIF の Orientation の値（1〜8）から向きにする。それ以外は `None`。
    #[must_use]
    pub fn from_exif(value: u16) -> Option<Self> {
        match value {
            1 => Some(Self::Normal),
            2 => Some(Self::MirrorHorizontal),
            3 => Some(Self::Rotate180),
            4 => Some(Self::MirrorVertical),
            5 => Some(Self::Transpose),
            6 => Some(Self::Rotate90),
            7 => Some(Self::Transverse),
            8 => Some(Self::Rotate270),
            _ => None,
        }
    }

    // 直したあとの (x, y) の画素が、元の画像のどの (x, y) から来るか。size は元の (幅, 高さ)。
    fn source(self, x: u32, y: u32, size: (u32, u32)) -> (u32, u32) {
        let (width, height) = size;
        match self {
            Self::Normal => (x, y),
            Self::MirrorHorizontal => (width - 1 - x, y),
            Self::Rotate180 => (width - 1 - x, height - 1 - y),
            Self::MirrorVertical => (x, height - 1 - y),
            Self::Transpose => (y, x),
            Self::Rotate90 => (y, height - 1 - x),
            Self::Transverse => (width - 1 - y, height - 1 - x),
            Self::Rotate270 => (width - 1 - y, x),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Orientation;
    use crate::image::Image;

    // 幅 3・高さ 2 の画像。左上から右へ、次の行へと、赤の値が 1〜6（a〜f）。
    fn sample() -> Image {
        let pixels = (1..=6u8).flat_map(|red| [red, 0, 0, 255]).collect();
        Image::new(3, 2, pixels).expect("長さは合っている")
    }

    // 画像の赤の値を、行ごとに並べる。
    fn reds(image: &Image) -> Vec<Vec<u8>> {
        let width = image.width() as usize;
        image
            .pixels()
            .chunks(width * 4)
            .map(|row| row.chunks(4).map(|pixel| pixel[0]).collect())
            .collect()
    }

    #[test]
    // a b c / d e f（1 2 3 / 4 5 6）を、EXIF の 8 つの向きで直した結果。
    fn exif_の八つの向きを正しい向きに直せる() {
        let expected = [
            (1, vec![vec![1, 2, 3], vec![4, 5, 6]]),
            (2, vec![vec![3, 2, 1], vec![6, 5, 4]]),
            (3, vec![vec![6, 5, 4], vec![3, 2, 1]]),
            (4, vec![vec![4, 5, 6], vec![1, 2, 3]]),
            (5, vec![vec![1, 4], vec![2, 5], vec![3, 6]]),
            (6, vec![vec![4, 1], vec![5, 2], vec![6, 3]]),
            (7, vec![vec![6, 3], vec![5, 2], vec![4, 1]]),
            (8, vec![vec![3, 6], vec![2, 5], vec![1, 4]]),
        ];

        for (value, grid) in expected {
            let orientation = Orientation::from_exif(value).expect("1〜8 は向き");
            let oriented = orientation.apply(&sample()).expect("直せる");
            assert_eq!(reds(&oriented), grid, "向き {value}");
        }
    }

    #[test]
    fn 縦横が入れ替わる向きは幅と高さも入れ替わる() {
        for value in [5, 6, 7, 8] {
            let oriented = Orientation::from_exif(value)
                .expect("向き")
                .apply(&sample())
                .expect("直せる");
            assert_eq!(
                (oriented.width(), oriented.height()),
                (2, 3),
                "向き {value}"
            );
        }
    }

    #[test]
    fn 向きの値が一から八の外なら向きではない() {
        assert_eq!(Orientation::from_exif(0), None);
        assert_eq!(Orientation::from_exif(9), None);
        assert_eq!(Orientation::from_exif(u16::MAX), None);
    }

    #[test]
    fn 画素の四バイトは向きを直しても透明度まで崩れない() {
        let pixels = vec![1, 2, 3, 4, 5, 6, 7, 8];
        let image = Image::new(2, 1, pixels).expect("長さは合っている");

        let oriented = Orientation::from_exif(2)
            .expect("向き")
            .apply(&image)
            .expect("直せる");

        assert_eq!(oriented.pixels(), [5, 6, 7, 8, 1, 2, 3, 4]);
    }
}
