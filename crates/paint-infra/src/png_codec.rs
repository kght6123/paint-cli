// paint_usecase::Image と MAX_BYTES は、usecase が再公開している、画像の型と画素列の大きさの上限（paint-domain のもの）。MAX_BYTES は、巨大な大きさを名乗る PNG でメモリを使い切らないための歯止めにも使う。
use paint_usecase::codec::ImageCodec;
use paint_usecase::error::Error;
use paint_usecase::{Image, MAX_BYTES};
// png は外のクレート。Decoder は PNG を読む部品、Transformations は読むときの変換の指定、ColorType は色の並びの種類。
// Encoder と Writer は PNG を書く部品、BitDepth は1色あたりのビット数、SrgbRenderingIntent は sRGB の印（sRGB チャンク）に書く「見せ方の意図」。
use png::{
    BitDepth, ColorType, Decoder, Encoder, Reader, SrgbRenderingIntent, Transformations, Writer,
};
// Cursor は、メモリ上のバイト列を「ファイルのように」読めるようにする。
use std::io::Cursor;

// 中身を持たない構造体。ImageCodec の約束を実装するためだけの型。
pub struct PngCodec;

// PNG で ImageCodec（画像を読む約束）を実装する。
impl ImageCodec for PngCodec {
    // PNG のバイト列を、straight alpha の sRGB 8bit RGBA の画像にする。
    fn decode(&self, bytes: &[u8]) -> Result<Image, Error> {
        // 上限は init の画像と同じ MAX_BYTES。
        self.decode_within(bytes, MAX_BYTES)
    }

    // 画像を PNG のバイト列にする。赤・緑・青・透明度の4バイトを、そのまま書く（straight alpha を変えない）。
    fn encode(&self, image: &Image) -> Result<Vec<u8>, Error> {
        // 書き出し先は、メモリ上の Vec。ファイルに書くのは paint-cli の側。
        let mut out = Vec::new();
        // &mut out で、out を書き換える形で貸す。writer が使われなくなるまで、out は他から使えない。
        let mut writer = header_writer(&mut out, image)?;

        // 画素を書く。finish() で PNG の終わりを書く。finish は writer を消費する（使い終わる）ので、そのあと out を返せる。
        writer.write_image_data(image.pixels()).map_err(failed)?;
        writer.finish().map_err(failed)?;

        Ok(out)
    }
}

// impl は、型に直接つける関数（メソッド）の定義。trait ではなく、PngCodec 自身の関数。
impl PngCodec {
    // decode と同じ。ただし、最終的な画像（幅×高さ×4 バイト）の上限を max_rgba にする。外部の画像のように、init の画像（MAX_BYTES）より小さい上限で、確保の前に断りたいときに使う。
    /// # Errors
    /// PNG として読めないとき、画像が大きすぎるとき（どちらも入力の誤り）。
    pub fn decode_within(&self, bytes: &[u8], max_rgba: usize) -> Result<Image, Error> {
        // PNG の読み手を開く（形が壊れていれば入力の誤り。? はその誤りで関数を終える）。
        let mut reader = open_reader(bytes)?;
        // 読む前に、大きさを2つの面で確かめる（下の buffer_size）。
        let size = buffer_size(&reader, max_rgba)?;
        // 0 で埋めた、読み込み先の入れ物。
        let mut buffer = vec![0; size];

        // next_frame は、画素を buffer に書く。info は、幅・高さ・色の種類などの情報。&mut buffer は、書き換える借り方。
        let info = reader.next_frame(&mut buffer).map_err(invalid)?;
        // &buffer[..n] は、先頭から n 個のスライス。読んだ分だけを使う。
        // 16 ビットの画素は、四捨五入で 8 ビットにする。8 ビットはそのまま。
        let samples = to_eight(info.bit_depth, &buffer[..info.buffer_size()]);
        let rgba = to_rgba(info.color_type, &samples)?;

        // Image::new の失敗（ImageError）は、? が From で paint の Error（入力の誤り）に変える。
        Ok(Image::new(info.width, info.height, rgba)?)
    }
}

// ヘッダ（大きさ・色の種類）を書いて、画素を書く Writer を返す。'a は、Writer が out を借りている間の長さを表す名前（ライフタイム）。
fn header_writer<'a>(
    out: &'a mut Vec<u8>,
    image: &Image,
) -> Result<Writer<&'a mut Vec<u8>>, Error> {
    let mut encoder = Encoder::new(out, image.width(), image.height());
    encoder.set_color(ColorType::Rgba);
    encoder.set_depth(BitDepth::Eight);
    // sRGB の印を付ける。この画像の色が sRGB であることを、見る側に伝える。
    encoder.set_source_srgb(SrgbRenderingIntent::Perceptual);
    encoder.write_header().map_err(failed)
}

// 書き出しの失敗は、利用者の入力のせいではないので、内部エラー（1）にする。
fn failed(error: png::EncodingError) -> Error {
    Error::Internal(format!("PNG を書けません: {error}"))
}

// ヘッダまで読んで、画素を取り出す Reader を返す。Reader<...> の < > は、中で使う型（ジェネリクス）。
fn open_reader(bytes: &[u8]) -> Result<Reader<Cursor<&[u8]>>, Error> {
    let mut decoder = Decoder::new(Cursor::new(bytes));
    // EXPAND は、パレットの画像や、1〜4 ビットの画像、透明の指定（tRNS）を、普通の色の並びに広げる。16 ビットはそのまま取り出し、あとで四捨五入で 8 ビットにする（to_eight）。
    // 透明度は、そのまま（straight alpha）で取り出す。黒との掛け算はしない。
    decoder.set_transformations(Transformations::EXPAND);
    decoder.read_info().map_err(invalid)
}

// 読み込む前に、大きさが上限以内かを確かめる。確かめるのは2つ。
// 1つめは、最終的な画像（幅×高さ×4 バイトの RGBA）。1ビットのグレーのように、元の PNG は小さくても、広げると 32 倍になる画像を、広げる前に断る。
// 2つめは、png が画素を書き出すときの入れ物の大きさ（output_buffer_size。大きすぎて数えられなければ None）。
// max_rgba は、最終的な画像（RGBA）の上限（バイト）。
fn buffer_size(reader: &Reader<Cursor<&[u8]>>, max_rgba: usize) -> Result<usize, Error> {
    let info = reader.info();
    // byte_len は、幅×高さ×4（Result）。.ok() で失敗を None にし、filter で上限を超えたら None、ok_or_else で None をエラーに変える。
    Image::byte_len(info.width, info.height)
        .ok()
        // 上限は引数の max_rgba（以下なら通す）。
        .filter(|&rgba| rgba <= max_rgba)
        .ok_or_else(too_large)?;
    reader
        .output_buffer_size()
        .filter(|&size| size <= MAX_BYTES)
        .ok_or_else(too_large)
}

// 16 ビット（0〜65535）を 8 ビット（0〜255）に、四捨五入で変える。value×255÷65535 を、足し算 32767（65535 の半分）で四捨五入にしている。
// u32::from で広げてから掛ける（u16 のままだとあふれる）。u8::try_from は、入りきらなければ Err。ここでは起きない。
fn round_to_eight(value: u16) -> u8 {
    let scaled = (u32::from(value) * 255 + 32767) / 65535;
    u8::try_from(scaled).unwrap_or(255)
}

// 色の値を 8 ビットにそろえる。16 ビットは2バイト（上位が先）で1つの値なので、2バイトずつ読んで丸める。
// |&pair| は、借りた2バイトの組から中身を取り出す。u16::from_be_bytes は、上位が先の2バイトを1つの数にする。
// EXPAND のあとは 8 か 16 ビットのはずだが、BitDepth の形は全部書いておく（_ で括らない）。
fn to_eight(depth: BitDepth, data: &[u8]) -> Vec<u8> {
    match depth {
        BitDepth::Sixteen => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| round_to_eight(u16::from_be_bytes(pair)))
            .collect(),
        BitDepth::One | BitDepth::Two | BitDepth::Four | BitDepth::Eight => data.to_vec(),
    }
}

// png の失敗を、入力の誤り（終了コード2）にする。
fn invalid(error: png::DecodingError) -> Error {
    Error::InvalidInput(format!("PNG として読めません: {error}"))
}

// 色の種類ごとに、1 画素 4 バイト（赤・緑・青・透明度）にそろえる。
// 透明度が無い画像は 255（不透明）、グレーは赤・緑・青に同じ値を入れる。
fn to_rgba(color: ColorType, data: &[u8]) -> Result<Vec<u8>, Error> {
    match color {
        // 4バイトのまま。to_vec() は、借りた並びから Vec を作る（複製）。
        ColorType::Rgba => Ok(data.to_vec()),
        ColorType::Rgb => Ok(data
            // as_chunks::<3>() は、並びを3つずつの組に分ける。.0 は、組のほう（あまりは .1）。
            // |[r, g, b]| は、クロージャの引数で、3つの値に分けて名前を付ける（パターン）。flat_map は、1つから4つの値を作って、1列につなげる。
            // *r は、借りた値の中身を取り出す。
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|[r, g, b]| [*r, *g, *b, 255])
            .collect()),
        // |&g| は、借りた値から中身を取り出して g にする。
        ColorType::Grayscale => Ok(data.iter().flat_map(|&g| [g, g, g, 255]).collect()),
        ColorType::GrayscaleAlpha => Ok(data
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|[g, a]| [*g, *g, *g, *a])
            .collect()),
        // EXPAND でパレットは広がっているので、ここには来ない。来たら、読めない画像として断る。
        ColorType::Indexed => Err(Error::InvalidInput(
            "パレット画像を展開できませんでした".to_string(),
        )),
    }
}

// 大きすぎる画像を断るエラー。
fn too_large() -> Error {
    Error::InvalidInput("画像が大きすぎます".to_string())
}

#[cfg(test)]
mod tests {
    // テストでは、png のエンコーダで PNG を作って、読み込みに渡す。
    use super::PngCodec;
    use paint_usecase::Image;
    use paint_usecase::codec::ImageCodec;
    use paint_usecase::error::Error;
    use png::{BitDepth, ColorType, Encoder};

    // 色の種類・ビットの深さ・大きさ・画素から PNG のバイト列を作る補助。configure で、パレットなどの追加の指定をする。
    fn png_bytes(
        color: ColorType,
        depth: BitDepth,
        size: (u32, u32),
        data: &[u8],
        // impl FnOnce(...) は「1回だけ呼べるクロージャ」。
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

    // PNG を読んで、画素の並びだけを返す補助。
    fn decode(bytes: &[u8]) -> Vec<u8> {
        let image = PngCodec
            .decode(bytes)
            .unwrap_or_else(|error| panic!("読めません: {error}"));
        image.pixels().to_vec()
    }

    #[test]
    // 4画素。透明（alpha 0）でも赤・緑・青の値が残ること、半透明の値が変わらないことを見る。|_| {} は何もしないクロージャ。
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

        assert_eq!(decode(&bytes), [0xAA, 0x01, 0xFF, 0x80]);
    }

    #[test]
    // 0x40FF = 16639 は、8 ビットで 64.74。切り捨てなら 64（0x40）、四捨五入なら 65（0x41）。0x00FF = 255 は 0.99 なので 1。
    fn 十六ビットから八ビットへは切り捨てでなく四捨五入になる() {
        let data = [0x40, 0xFF, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0xFF];
        let bytes = png_bytes(ColorType::Rgba, BitDepth::Sixteen, (1, 1), &data, |_| {});

        assert_eq!(decode(&bytes), [0x41, 0x01, 0x00, 0xFF]);
    }

    #[test]
    // グレー（1 画素 = 2 バイト）の 2 画素。
    fn 十六ビットのグレーも四捨五入で八ビットになる() {
        let data = [0x40, 0xFF, 0x00, 0x00];
        let bytes = png_bytes(
            ColorType::Grayscale,
            BitDepth::Sixteen,
            (2, 1),
            &data,
            |_| {},
        );

        assert_eq!(decode(&bytes), [0x41, 0x41, 0x41, 255, 0, 0, 0, 255]);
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
    // 幅 60000 × 高さ 60000 のヘッダだけを作り、画素のデータの代わりに空の IDAT（画素の入れ物の印）を足す。画素を作る前に大きさで断る。
    // let Err(..) = .. else { } は、形が合わなければ else で抜ける（ここでは panic! で落とす）。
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

    // 透明（alpha 0）の白、ほぼ透明、半透明、不透明を1つずつ持つ 2×2 の画像。
    fn sample_image() -> Image {
        let pixels = vec![
            255, 255, 255, 0, 250, 240, 230, 1, 10, 20, 30, 128, 1, 2, 3, 255,
        ];
        Image::new(2, 2, pixels).expect("長さは合っている")
    }

    #[test]
    // Ok(image) は、Result の成功の値。assert_eq! で Result ごと比べる。
    fn 書き出した_png_を読み戻すと同じ画素になる() {
        let image = sample_image();

        let bytes = PngCodec.encode(&image).expect("書ける");

        assert_eq!(PngCodec.decode(&bytes), Ok(image));
    }

    #[test]
    fn 書き出す_png_は_rgba_の8ビットで_srgb_の印を持つ() {
        let bytes = PngCodec.encode(&sample_image()).expect("書ける");

        // reader.info() は、PNG のヘッダの情報（色の種類・ビット数・sRGB の印など）。
        let decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
        let reader = decoder.read_info().expect("読める");
        let info = reader.info();
        assert_eq!(info.color_type, ColorType::Rgba);
        assert_eq!(info.bit_depth, BitDepth::Eight);
        assert!(info.srgb.is_some());
    }

    #[test]
    fn 同じ画像を2回書き出すと同じバイト列になる() {
        let image = sample_image();

        let first = PngCodec.encode(&image).expect("書ける");
        let second = PngCodec.encode(&image).expect("書ける");

        assert_eq!(first, second);
    }

    #[test]
    // 20000×20000 の 1 ビットのグレーは、元は約 50MB だが、RGBA にすると約 1.6GB になる。広げたあとの大きさで断る。
    fn 広げたあとの大きさで断る_グレー1ビットでも() {
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, 20_000, 20_000);
        encoder.set_color(ColorType::Grayscale);
        encoder.set_depth(BitDepth::One);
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

    #[test]
    fn decode_within_は上限ちょうどの画像を通し_1_バイト超えれば断る() {
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, 3, 2);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        let mut writer = encoder.write_header().expect("書ける");
        // [7; 24] は、7 を 24 個並べた配列（3×2 画素 × 4 バイト）。
        writer.write_image_data(&[7; 24]).expect("書ける");
        writer.finish().expect("書ける");

        // 3×2×4 = 24 バイト。上限 24 は通り、23 は断る（init と同じ MAX_BYTES の decode は、どちらも通る）。
        assert!(PngCodec.decode_within(&bytes, 24).is_ok());
        // 23 バイトの上限では断る（画像は 24 バイト）。
        let result = PngCodec.decode_within(&bytes, 23);

        let Err(Error::InvalidInput(message)) = result else {
            panic!("入力の誤りになるはずです: {result:?}");
        };
        assert!(message.contains("大きすぎ"), "{message}");
        // MAX_BYTES の decode なら通る。
        assert!(PngCodec.decode(&bytes).is_ok());
    }
}
