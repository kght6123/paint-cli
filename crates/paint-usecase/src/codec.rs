use crate::error::Error;
use paint_domain::image::Image;

// trait は、「このメソッドを持つ」という約束。中身は書かず、使う側（usecase）は約束だけ知る。
// 中身は paint-infra が実装する（usecase が PNG の読み方を知らなくてよい）。
pub trait ImageCodec {
    /// ファイルの中身（バイト列）を画像にする。
    /// # Errors
    /// 読めない形式のとき（`Error::InvalidInput`）。
    // 約束なので、本体の { } の代わりに ; で終える。
    fn decode(&self, bytes: &[u8]) -> Result<Image, Error>;

    /// 画像を PNG のバイト列にする。sRGB・RGBA・8bit。同じ画像からは、いつも同じバイト列になる。
    /// # Errors
    /// 書き出せないとき。
    fn encode(&self, image: &Image) -> Result<Vec<u8>, Error>;
}
