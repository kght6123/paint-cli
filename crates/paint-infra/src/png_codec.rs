use paint_usecase::Image;
use paint_usecase::codec::ImageCodec;
use paint_usecase::error::Error;
use png::{ColorType, Decoder, Reader, Transformations};
use std::io::Cursor;

const MAX_BYTES: usize = 512 * 1024 * 1024;

pub struct PngCodec;

impl ImageCodec for PngCodec {
    fn decode(&self, bytes: &[u8]) -> Result<Image, Error> {
        let mut reader = open_reader(bytes)?;
        let size = reader
            .output_buffer_size()
            .filter(|&size| size <= MAX_BYTES)
            .ok_or_else(too_large)?;
        let mut buffer = vec![0; size];

        let info = reader.next_frame(&mut buffer).map_err(invalid)?;
        let rgba = to_rgba(info.color_type, &buffer[..info.buffer_size()])?;

        Ok(Image::new(info.width, info.height, rgba)?)
    }
}

fn open_reader(bytes: &[u8]) -> Result<Reader<Cursor<&[u8]>>, Error> {
    let mut decoder = Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    decoder.read_info().map_err(invalid)
}

fn invalid(error: png::DecodingError) -> Error {
    Error::InvalidInput(format!("PNG として読めません: {error}"))
}

fn to_rgba(color: ColorType, data: &[u8]) -> Result<Vec<u8>, Error> {
    match color {
        ColorType::Rgba => Ok(data.to_vec()),
        ColorType::Rgb => Ok(data
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|[r, g, b]| [*r, *g, *b, 255])
            .collect()),
        ColorType::Grayscale => Ok(data.iter().flat_map(|&g| [g, g, g, 255]).collect()),
        ColorType::GrayscaleAlpha => Ok(data
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|[g, a]| [*g, *g, *g, *a])
            .collect()),
        ColorType::Indexed => Err(Error::InvalidInput(
            "パレット画像を展開できませんでした".to_string(),
        )),
    }
}

fn too_large() -> Error {
    Error::InvalidInput("画像が大きすぎます".to_string())
}

#[cfg(test)]
mod tests {
    use super::PngCodec;
    use paint_usecase::codec::ImageCodec;
    use paint_usecase::error::Error;
    use png::{BitDepth, ColorType, Encoder};

    fn png_bytes(
        color: ColorType,
        depth: BitDepth,
        size: (u32, u32),
        data: &[u8],
        configure: impl FnOnce(&mut Encoder<&mut Vec<u8>>),
    ) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = Encoder::new(&mut out, size.0, size.1);
        encoder.set_color(color);
        encoder.set_depth(depth);
        configure(&mut encoder);
        let mut writer = encoder
            .write_header()
            .unwrap_or_else(|error| panic!("ヘッダを書けません: {error}"));
        writer
            .write_image_data(data)
            .unwrap_or_else(|error| panic!("画素を書けません: {error}"));
        writer
            .finish()
            .unwrap_or_else(|error| panic!("終わりを書けません: {error}"));
        out
    }

    fn decode(bytes: &[u8]) -> Vec<u8> {
        let image = PngCodec
            .decode(bytes)
            .unwrap_or_else(|error| panic!("読めません: {error}"));
        image.pixels().to_vec()
    }

    #[test]
    fn rgba_は透明な画素の色も半透明の値もそのまま読める() {
        let data = [255, 0, 0, 0, 10, 20, 30, 128, 1, 2, 3, 255, 0, 0, 0, 1];
        let bytes = png_bytes(ColorType::Rgba, BitDepth::Eight, (2, 2), &data, |_| {});

        assert_eq!(decode(&bytes), data);
    }

    #[test]
    fn rgb_は不透明の_rgba_になる() {
        let bytes = png_bytes(
            ColorType::Rgb,
            BitDepth::Eight,
            (2, 1),
            &[1, 2, 3, 4, 5, 6],
            |_| {},
        );

        assert_eq!(decode(&bytes), [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn グレーは_rgb_に広げて不透明にする() {
        let bytes = png_bytes(
            ColorType::Grayscale,
            BitDepth::Eight,
            (2, 1),
            &[7, 200],
            |_| {},
        );

        assert_eq!(decode(&bytes), [7, 7, 7, 255, 200, 200, 200, 255]);
    }

    #[test]
    fn グレーと透明度は_rgb_に広げて透明度を保つ() {
        let bytes = png_bytes(
            ColorType::GrayscaleAlpha,
            BitDepth::Eight,
            (1, 2),
            &[9, 0, 50, 77],
            |_| {},
        );

        assert_eq!(decode(&bytes), [9, 9, 9, 0, 50, 50, 50, 77]);
    }

    #[test]
    fn パレット画像は色と透明度を展開して読める() {
        let bytes = png_bytes(ColorType::Indexed, BitDepth::Eight, (2, 1), &[1, 0], |e| {
            e.set_palette(vec![10, 20, 30, 40, 50, 60]);
            e.set_trns(vec![255, 99]);
        });

        assert_eq!(decode(&bytes), [40, 50, 60, 99, 10, 20, 30, 255]);
    }

    #[test]
    fn 十六ビットの色は八ビットにして読める() {
        let data = [0xAB, 0x12, 0x00, 0xFF, 0xFF, 0xFF, 0x80, 0x00];
        let bytes = png_bytes(ColorType::Rgba, BitDepth::Sixteen, (1, 1), &data, |_| {});

        assert_eq!(decode(&bytes), [0xAB, 0x00, 0xFF, 0x80]);
    }

    #[test]
    fn 幅と高さを読み取る() {
        let bytes = png_bytes(ColorType::Rgba, BitDepth::Eight, (3, 2), &[0; 24], |_| {});

        let image = PngCodec.decode(&bytes).expect("読める");

        assert_eq!((image.width(), image.height()), (3, 2));
    }

    #[test]
    fn png_でない中身は入力の誤りになる() {
        let result = PngCodec.decode(b"GIF89a not a png");

        assert!(matches!(result, Err(Error::InvalidInput(_))));
    }

    #[test]
    fn 途中で切れた_png_は入力の誤りになる() {
        let data = [5; 64];
        let bytes = png_bytes(ColorType::Rgba, BitDepth::Eight, (4, 4), &data, |_| {});

        let result = PngCodec.decode(&bytes[..bytes.len() / 2]);

        assert!(matches!(result, Err(Error::InvalidInput(_))));
    }

    #[test]
    fn 巨大な大きさを名乗る_png_は読まずに断る() {
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, 60_000, 60_000);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        let writer = encoder
            .write_header()
            .unwrap_or_else(|error| panic!("ヘッダを書けません: {error}"));
        drop(writer);
        bytes.truncate(bytes.len() - 12);
        bytes.extend_from_slice(&[0, 0, 0, 0, b'I', b'D', b'A', b'T', 0x35, 0xAF, 0x06, 0x1E]);

        let result = PngCodec.decode(&bytes);

        let Err(Error::InvalidInput(message)) = result else {
            panic!("入力の誤りになるはずです: {result:?}");
        };
        assert!(message.contains("大きすぎ"), "{message}");
    }
}
