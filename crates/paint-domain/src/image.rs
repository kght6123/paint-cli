// 画素列（幅×高さ×4 バイト）の大きさの上限。512 MiB。const は、プログラムの間ずっと変わらない値。1024 を2回掛けて KiB、MiB にしている。png を読むとき、blob を読むときに、これを超えるものを断る。
pub const MAX_BYTES: usize = 512 * 1024 * 1024;

// 画像を作れなかった理由。Empty は幅か高さが0、LengthMismatch は画素の長さが 幅×高さ×4 と違う、TooLarge は大きすぎて数えられない。
// derive の意味は error.rs で説明済み。
#[derive(Debug, Eq, PartialEq)]
pub enum ImageError {
    Empty,
    LengthMismatch,
    TooLarge,
}

// 画像。幅・高さ・画素列（赤・緑・青・透明度の順に 1 画素 4 バイト。straight alpha の sRGB 8bit）を持つ。
// Clone は .clone() で複製できる。Vec<u8> は、バイトを並べた伸びる配列。u32 は 32 ビットの符号なしの整数。
// フィールドに pub を付けていないので、外からは直接作れない。Image::new を通すと、長さが合っていることが保証される。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Image {
    height: u32,
    pixels: Vec<u8>,
    width: u32,
}

// Image に、関数とメソッドを足す（impl は error.rs で説明済み）。
impl Image {
    /// 画像を作る。
    /// # Errors
    /// 幅か高さが0のとき、画素列の長さが 幅×高さ×4 と違うとき、または大きすぎて数えられないとき。
    // &self が無い関数は、Image::new(...) の形で呼ぶ（関連関数）。Self は Image のこと。
    // Result<Self, ImageError> は、成功なら Image、失敗なら ImageError。
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, ImageError> {
        // ? は、Err ならその場で関数を抜けてエラーを返す。Ok なら中の値を取り出す。
        let expected = Self::byte_len(width, height)?;
        // .len() は要素の数。!= は「等しくない」。長さが合わなければ、作らずにエラーを返す。
        if pixels.len() != expected {
            // return は、関数をここで終えて値を返す。Err(...) は失敗の値。
            return Err(ImageError::LengthMismatch);
        }
        // Ok(...) は成功の値。Self { 名前, ... } で構造体を作る。名前だけ書くと、同じ名前の変数を入れる（height: height の省略）。
        Ok(Self {
            height,
            pixels,
            width,
        })
    }

    #[must_use]
    // 値を読むだけのメソッド。フィールドは非公開なので、外からはこれで読む。
    pub fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        // & は借りる。コピーせず、持ち主（Image）のまま中身を見せる。
        &self.pixels
    }

    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    // usize は、配列の長さなどに使う整数（環境のポインタの幅と同じ）。
    // 幅×高さ×4 を計算する。幅か高さが0なら Empty、掛け算があふれたら TooLarge にする。読み込む前に「この大きさの画素列は作ってよいか」を調べるのにも使うので pub にしている。
    pub fn byte_len(width: u32, height: u32) -> Result<usize, ImageError> {
        // || は「または」。どちらかが 0 なら、画素が1つも無い画像になる。
        if width == 0 || height == 0 {
            return Err(ImageError::Empty);
        }
        // u64::from は、小さい整数（u32）を大きい整数（u64）に広げる。広げてから掛けるので、途中ではあふれない。
        // checked_mul は、掛け算があふれたら None、あふれなければ Some(結果) を返す。
        // and_then(|x| ...) は、Some のときだけ次の計算を続ける。|x| 式 はクロージャ（その場で書く無名関数）。
        // usize::try_from(..).ok() は、入りきらなければ None にする。ok_or(...) は、None を指定したエラーに変える。
        u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|count| count.checked_mul(4))
            .and_then(|bytes| usize::try_from(bytes).ok())
            .ok_or(ImageError::TooLarge)
    }
}

#[cfg(test)]
mod tests {
    // { } で、同じ場所から2つの名前をまとめて使う。
    use super::{Image, ImageError, MAX_BYTES};

    #[test]
    fn 長さが幅かける高さかける4なら作れる() {
        // vec![0; 8] は、0 を 8 個並べた Vec を作るマクロ。expect("...") は、失敗ならメッセージつきで止まる（テストの中だけで使ってよい）。
        let image = Image::new(2, 1, vec![0; 8]).expect("長さは合っている");

        // (a, b) はタプル（値の組）。組どうしを == で比べる。
        assert_eq!((image.width(), image.height()), (2, 1));
        assert_eq!(image.pixels().len(), 8);
    }

    #[test]
    fn 長さが足りなければ作れない() {
        // 2×2 画素なら 16 バイト要るが、15 バイトしかない。
        let result = Image::new(2, 2, vec![0; 15]);

        assert_eq!(result, Err(ImageError::LengthMismatch));
    }

    #[test]
    fn 長さが多すぎても作れない() {
        let result = Image::new(1, 1, vec![0; 5]);

        assert_eq!(result, Err(ImageError::LengthMismatch));
    }

    #[test]
    fn 画素列の長さは幅かける高さかける4で数える() {
        assert_eq!(Image::byte_len(3, 5), Ok(60));
        assert_eq!(
            Image::byte_len(u32::MAX, u32::MAX),
            Err(ImageError::TooLarge)
        );
    }

    #[test]
    fn 画素列の上限は512メビバイトで幅高さ4の最大の画像が入る() {
        // 8192×16384×4 バイトがちょうど上限。数の途中の _ は、読みやすくするための区切り。
        assert_eq!(MAX_BYTES, 536_870_912);
        assert_eq!(Image::byte_len(8192, 16384), Ok(MAX_BYTES));
    }

    #[test]
    fn 幅か高さが0の画像は作れない() {
        // 幅だけ 0、高さだけ 0、両方 0 のどれも断る。画素が無いので、画素列は空（長さ 0）でも作れない。
        assert_eq!(Image::new(0, 3, Vec::new()), Err(ImageError::Empty));
        assert_eq!(Image::new(3, 0, Vec::new()), Err(ImageError::Empty));
        assert_eq!(Image::new(0, 0, Vec::new()), Err(ImageError::Empty));
    }

    #[test]
    fn 画素列の長さを数えるときも0は通さない() {
        assert_eq!(Image::byte_len(0, 5), Err(ImageError::Empty));
        assert_eq!(Image::byte_len(5, 0), Err(ImageError::Empty));
    }

    #[test]
    fn 数えきれない大きさは大きすぎるとして断る() {
        // u32::MAX は u32 の最大値。掛けると u64 にも入らない。Vec::new() は空の Vec。
        let result = Image::new(u32::MAX, u32::MAX, Vec::new());

        assert_eq!(result, Err(ImageError::TooLarge));
    }
}
