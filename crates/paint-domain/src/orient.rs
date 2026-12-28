// EXIF の Orientation（向き 1〜8）を画素に反映する計算（DESIGN §4）。ここは計算だけで、EXIF の読み取りは paint-infra が受け持つ。
// crate:: はこのクレート（paint-domain）の先頭から数えたパス。{ } で 2 つの名前を同時に取り込む。
use crate::image::{Image, ImageError};

// 向き。名前は「見えている絵を正しい向きにするために、画素へ何をするか」。値 1〜8 は EXIF の Orientation と同じ順。
// Copy は、代入しても元の値がそのまま使える印。Eq は「完全に等しいか」を比べられる印（PartialEq の上位）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
// enum は「いくつかの形のうちどれか」。ここの形は値を持たない（8 つの向き）。形の並びは名前順（clippy の項目の並びの決まり）。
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

// impl 型 { } は、その型にメソッドを足す。
impl Orientation {
    /// 直した画像。向きが 5〜8 のときは、幅と高さが入れ替わる。
    /// # Errors
    /// 画像を作れないとき（幅×高さが大きすぎて数えられない場合。読み込みの上限の内側では起きない）。
    // self は、メソッドを呼んだ値そのもの（借りずに受け取る）。Copy なので、呼んだあとも元の向きを使える。
    // &Image は画像を借りる（コピーしない）。Result<Image, ImageError> は成功なら新しい画像、失敗なら誤り。
    pub fn apply(self, image: &Image) -> Result<Image, ImageError> {
        // (a, b) = (x, y) は、組（タプル）を 2 つの変数に分ける。
        let (width, height) = (image.width(), image.height());
        // matches!(値, 形 | 形) は、値がどれかの形に当てはまれば true。| は「または」。
        let swaps = matches!(
            self,
            Self::Transpose | Self::Rotate90 | Self::Transverse | Self::Rotate270
        );
        // if は式で、値を返せる。{ } の最後の式（; が無い）がその値になる。
        let (out_width, out_height) = if swaps {
            (height, width)
        } else {
            (width, height)
        };
        // as usize は、数の型を usize（配列の添字に使う整数）に変える。
        let columns = width as usize;
        // Vec::with_capacity(n) は、n 個分の場所を先に確保した空の伸びる配列。let mut は、あとで中身を変えられる変数。
        let mut pixels = Vec::with_capacity(image.pixels().len());

        // 0..n は 0 から n の手前までの範囲。for は範囲の値を 1 つずつ取り出して繰り返す。出力の行 y ごと、列 x ごとに、元のどの画素かを調べる。
        for y in 0..out_height {
            for x in 0..out_width {
                // self.source(...) は、下の source を呼ぶ。第 3 引数の (width, height) は組を 1 つの引数として渡している。
                let (from_x, from_y) = self.source(x, y, (width, height));
                let start = (from_y as usize * columns + from_x as usize) * 4;
                // &image.pixels()[start..start + 4] は、画素の列の start から 4 バイトを借りたスライス。extend_from_slice は、それを pixels の後ろに足す。
                pixels.extend_from_slice(&image.pixels()[start..start + 4]);
            }
        }

        // 最後の式（; なし）が、関数の戻り値。Image::new は長さが合っているかを確かめて Result を返す。
        Image::new(out_width, out_height, pixels)
    }

    /// EXIF の Orientation の値（1〜8）から向きにする。それ以外は `None`。
    // must_use は、戻り値を使わずに捨てると警告が出る指示。
    #[must_use]
    // Option<Self> は、向きがある（Some(向き)）か、無い（None）か。Self は Orientation のこと。
    pub fn from_exif(value: u16) -> Option<Self> {
        // match は値の形ごとに処理を分ける。1 => ... は、値が 1 のとき。_ は「残り全部」で、数の match では必要。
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
    // pub が無いので、このファイルの中だけで使える。size は (幅, 高さ) の組。
    fn source(self, x: u32, y: u32, size: (u32, u32)) -> (u32, u32) {
        // 組を 2 つの変数に分ける。
        let (width, height) = size;
        // self（向き）の形ごとに、元の画素の場所の式を選ぶ。enum の match は全部の形を書かないとコンパイルできない（書き忘れが赤になる）。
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
    // #[cfg(test)] の mod tests は、テストのときだけ組み込む。use super::... は、1 つ上（この mod の外）の名前を使う。
    use super::Orientation;
    use crate::image::Image;

    // 幅 3・高さ 2 の画像。左上から右へ、次の行へと、赤の値が 1〜6（a〜f）。
    fn sample() -> Image {
        // 1..=6u8 は 1 から 6 までを含む範囲（u8 型）。flat_map は、1 つの値から 4 バイトの配列を作って 1 列につなぐ。
        let pixels = (1..=6u8).flat_map(|red| [red, 0, 0, 255]).collect();
        Image::new(3, 2, pixels).expect("長さは合っている")
    }

    // 画像の赤の値を、行ごとに並べる。
    // chunks(n) は、n 個ずつの塊に分ける。|row| ... は、塊 1 つを受けるクロージャ。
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
        // 配列の中の (1, vec![...]) は、(向きの値, 期待する並び) の組。vec![ ] は Vec を作るマクロ。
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

        // 組を分けて取り出しながら繰り返す。assert_eq! の最後の文字列は、失敗したときに出す説明（{value} を埋める）。
        for (value, grid) in expected {
            let orientation = Orientation::from_exif(value).expect("1〜8 は向き");
            let oriented = orientation.apply(&sample()).expect("直せる");
            assert_eq!(reds(&oriented), grid, "向き {value}");
        }
    }

    #[test]
    // [5, 6, 7, 8] は配列。for は配列の要素を 1 つずつ取り出す。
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
        // None は「値が無い」の印。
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
