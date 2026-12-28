// 入力ファイル（paint init --from）の形式を、拡張子ではなく先頭のバイト（マジック）で見分けて読む。
use crate::jpeg_codec::decode_jpeg;
use crate::png_codec::PngCodec;
use paint_usecase::codec::ImageCodec;
use paint_usecase::error::Error;
use paint_usecase::{Image, MAX_BYTES};

// JPEG は、SOI（FF D8）のあとに、次の区画の FF が続く。
const JPEG_MAGIC: &[u8] = &[0xFF, 0xD8, 0xFF];
// PNG の署名の 8 バイト。
const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

// 読むときは PNG か JPEG を見分け、書くときは PNG にする。
pub struct InputCodec;

impl ImageCodec for InputCodec {
    fn decode(&self, bytes: &[u8]) -> Result<Image, Error> {
        if bytes.starts_with(PNG_MAGIC) {
            return PngCodec.decode(bytes);
        }
        if bytes.starts_with(JPEG_MAGIC) {
            return decode_jpeg(bytes, MAX_BYTES);
        }
        Err(Error::InvalidInput(
            "PNG か JPEG として読めません（先頭のバイトが、どちらの形式でもありません）"
                .to_string(),
        ))
    }

    fn encode(&self, image: &Image) -> Result<Vec<u8>, Error> {
        PngCodec.encode(image)
    }
}

#[cfg(test)]
mod tests {
    use super::InputCodec;
    use crate::test_jpeg::{exif_body, jpeg};
    use paint_usecase::Image;
    use paint_usecase::codec::ImageCodec;
    use paint_usecase::error::Error;

    #[test]
    fn png_は先頭のバイトで見分けて読む() {
        let image = Image::new(1, 1, vec![1, 2, 3, 4]).expect("長さは合っている");
        let bytes = InputCodec.encode(&image).expect("書ける");

        assert_eq!(InputCodec.decode(&bytes), Ok(image));
    }

    #[test]
    fn jpeg_は先頭のバイトで見分けて読む() {
        let bytes = jpeg((1, 1), &[vec![77]], &[]);

        let image = InputCodec.decode(&bytes).expect("読める");

        assert_eq!(&image.pixels()[..4], [77, 77, 77, 255]);
    }

    #[test]
    fn jpeg_の向きは_init_と同じ入口でも反映される() {
        let bytes = jpeg((2, 1), &[vec![10, 200]], &[(0xE1, exif_body(6, true))]);

        let image = InputCodec.decode(&bytes).expect("読める");

        assert_eq!((image.width(), image.height()), (8, 16));
    }

    #[test]
    fn どちらの形式でもない中身は入力の誤りになる() {
        for bytes in [&b"GIF89a not an image"[..], b"", b"\xFF\xD8"] {
            let result = InputCodec.decode(bytes);

            assert!(matches!(result, Err(Error::InvalidInput(_))), "{bytes:?}");
        }
    }
}
