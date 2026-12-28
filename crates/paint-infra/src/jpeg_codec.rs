// JPEG を、PNG と同じ「straight alpha の sRGB 8bit RGBA」の画像にする（DESIGN §4）。EXIF の向きを反映してから、画素を確定する。
use crate::exif::orientation;
use paint_usecase::error::Error;
use paint_usecase::{Image, Orientation};
// Cursor は、メモリ上のバイト列を「ファイルのように」読めるようにする。
use std::io::Cursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
// { } で 2 つの名前を同時に取り込む。zune_jpeg::zune_core は、zune-jpeg が出し直している zune-core。直接の依存にしなくてよい。
use zune_jpeg::{ImageInfo, JpegDecoder};

/// JPEG のバイト列を、向きを直した画像にする。画像（幅×高さ×4 バイト）が `max_rgba` を超えるときは、画素を作る前に断る。
/// # Errors
/// JPEG として読めない・大きすぎる・CMYK など対応していない色の形式・EXIF が壊れている、のとき（どれも入力の誤り）。
// &[u8] は借りたバイト列。max_rgba は、幅×高さ×4 の上限。
pub fn decode_jpeg(bytes: &[u8], max_rgba: usize) -> Result<Image, Error> {
    // 出力は RGBA（透明度は 255）にそろえる。グレースケールも、赤・緑・青に同じ値が入る。
    // default() は既定の設定。.jpeg_set_out_colorspace(...) は、設定を 1 つ変えた新しい値を返す（メソッドをつなげる書き方）。
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    // let mut は、あとで状態が変わる変数（復号は内部の状態を進める）。
    let mut decoder = JpegDecoder::new_with_options(Cursor::new(bytes), options);
    // 見出しを読んでから、色の形式と大きさを取り出す（画素はまだ作らない）。
    // map_err(invalid) は、失敗の型だけを自作の Error に変える（invalid は下の関数）。
    // .map(|()| ...) は、成功のときだけクロージャを動かす。|()| は、中身が空（ユニット）の値を受ける引数。見出しを読んだあとの情報だけを取り出している。
    let (colorspace, info) = decoder
        .decode_headers()
        .map_err(invalid)
        .map(|()| (decoder.input_colorspace(), decoder.info()))?;
    // 対応していない形式と大きすぎる画像は、画素を作る前にここで断る。
    let (width, height) = checked_size(colorspace, info, max_rgba)?;
    // 向きは、画素を作る前に読む（壊れた EXIF の大きな JPEG を、復号の前に断る）。
    let direction = orientation(bytes)?;
    // decode は画素（RGBA の並び）を作る。Vec<u8> を返す。
    let pixels = decoder.decode().map_err(invalid)?;
    // Image::new の失敗（ImageError）は、? が From で paint の Error に変える。
    let image = Image::new(width, height, pixels)?;

    // 向きが無ければ、並べ替えずに（コピーせずに）そのまま返す。
    // == は値の比べ。Orientation は PartialEq を derive しているので使える。return で、ここで関数を終える。
    if direction == Orientation::Normal {
        return Ok(image);
    }
    Ok(direction.apply(&image)?)
}

// 対応する色の形式（カラー・グレースケール）で、画像が上限以内かを確かめて、(幅, 高さ) を返す。
// Option<ColorSpace> は、色の形式が分かった（Some）か、分からない（None）か。引数は 1 行に 1 つずつ並べている。
fn checked_size(
    colorspace: Option<ColorSpace>,
    info: Option<ImageInfo>,
    max_rgba: usize,
) -> Result<(u32, u32), Error> {
    // ColorSpace::YCbCr | ... は、どれかに当てはまれば true。Some(...) の中のパターンにも | を書ける。
    let supported = matches!(
        colorspace,
        Some(ColorSpace::YCbCr | ColorSpace::Luma | ColorSpace::RGB)
    );
    // 同じ名前 info で作り直す（let の作り直し）。None なら内部エラー。
    let info = info.ok_or_else(|| Error::Internal("JPEG の見出しを読めません".to_string()))?;
    // u32::from は、u16 を u32 に広げる。
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    // is_ok_and(|x| 条件) は、Ok で、しかも中身が条件を満たすなら true。
    let fits = Image::byte_len(width, height).is_ok_and(|rgba| rgba <= max_rgba);

    // ! は「でない」。{colorspace:?} は、Debug の形（{:?}）で埋める。
    if !supported {
        return Err(Error::InvalidInput(format!(
            "この JPEG の色の形式（{colorspace:?}）には対応していません。対応は、カラー（YCbCr・RGB）とグレースケールです"
        )));
    }
    if !fits {
        return Err(Error::InvalidInput("画像が大きすぎます".to_string()));
    }
    Ok((width, height))
}

// zune-jpeg の失敗を、入力の誤り（終了コード2）にする。
// {error:?} は、Debug の形で埋める。
fn invalid(error: zune_jpeg::errors::DecodeErrors) -> Error {
    Error::InvalidInput(format!("JPEG として読めません: {error:?}"))
}

#[cfg(test)]
mod tests {
    use super::decode_jpeg;
    use crate::test_jpeg::{exif_body, jpeg};
    use paint_usecase::MAX_BYTES;
    use paint_usecase::error::Error;

    // 3×2 ブロック（24×16 画素）。ブロックの値は左上から 10・50・90 / 130・170・210（a〜f）。
    // [u8; 6] は、u8 が 6 個の配列。
    const LEVELS: [u8; 6] = [10, 50, 90, 130, 170, 210];

    // 3×2 ブロックの灰色の JPEG に、向きの EXIF を付ける。
    fn gray_with_orientation(value: u16) -> Vec<u8> {
        jpeg(
            (3, 2),
            &[LEVELS.to_vec()],
            &[(0xE1, exif_body(value, false))],
        )
    }

    // 復号した画像を、ブロックの中心の画素の赤の値で、行ごとに並べる。
    // (0..n).map(|row| ...).collect() は、範囲の各値から要素を作って Vec にする。ブロックの中心（4, 4）の画素の赤を取る。
    fn grid(bytes: &[u8]) -> Vec<Vec<u8>> {
        let image = decode_jpeg(bytes, MAX_BYTES).expect("読める");
        let (width, height) = (image.width() as usize, image.height() as usize);
        (0..height / 8)
            .map(|row| {
                (0..width / 8)
                    .map(|column| image.pixels()[((row * 8 + 4) * width + column * 8 + 4) * 4])
                    .collect()
            })
            .collect()
    }

    #[test]
    fn グレースケールの_jpeg_は赤緑青に同じ値が入り不透明になる() {
        let bytes = jpeg((1, 1), &[vec![77]], &[]);

        let image = decode_jpeg(&bytes, MAX_BYTES).expect("読める");

        assert_eq!((image.width(), image.height()), (8, 8));
        assert!(
            image
                .pixels()
                .chunks(4)
                .all(|pixel| pixel == [77, 77, 77, 255])
        );
    }

    #[test]
    fn カラーの_jpeg_は赤緑青にして不透明になる() {
        // 輝度 76・青の色差 85・赤の色差 255 は、ほぼ純粋な赤（255, 0, 0）。
        let bytes = jpeg((1, 1), &[vec![76], vec![85], vec![255]], &[]);

        let image = decode_jpeg(&bytes, MAX_BYTES).expect("読める");

        let pixel = &image.pixels()[..4];
        assert!(
            pixel[0] >= 253 && pixel[1] <= 2 && pixel[2] <= 2,
            "{pixel:?}"
        );
        assert_eq!(pixel[3], 255);
    }

    #[test]
    fn 向きの無い_jpeg_は画素の並びをそのままにする() {
        let bytes = jpeg((3, 2), &[LEVELS.to_vec()], &[]);

        assert_eq!(grid(&bytes), [[10, 50, 90], [130, 170, 210]]);
    }

    #[test]
    fn exif_の八つの向きをどれも反映してから画素にする() {
        // 8 個の (向き, 期待する行の並び) の組。Vec<Vec<u8>> は、行の Vec の Vec。
        let expected: [(u16, Vec<Vec<u8>>); 8] = [
            (1, vec![vec![10, 50, 90], vec![130, 170, 210]]),
            (2, vec![vec![90, 50, 10], vec![210, 170, 130]]),
            (3, vec![vec![210, 170, 130], vec![90, 50, 10]]),
            (4, vec![vec![130, 170, 210], vec![10, 50, 90]]),
            (5, vec![vec![10, 130], vec![50, 170], vec![90, 210]]),
            (6, vec![vec![130, 10], vec![170, 50], vec![210, 90]]),
            (7, vec![vec![210, 90], vec![170, 50], vec![130, 10]]),
            (8, vec![vec![90, 210], vec![50, 170], vec![10, 130]]),
        ];

        for (value, rows) in expected {
            assert_eq!(grid(&gray_with_orientation(value)), rows, "向き {value}");
        }
    }

    #[test]
    fn 壊れた_exif_の_jpeg_は無視せず入力の誤りになる() {
        let result = decode_jpeg(&gray_with_orientation(9), MAX_BYTES);

        assert!(matches!(result, Err(Error::InvalidInput(m)) if m.contains("EXIF")));
    }

    #[test]
    // windows(2) は、2 バイトずつずらしながら見る窓。.position(|pair| 条件) は、条件に合う最初の場所（Option）。bytes[n] = v は、n 番目のバイトを書き換える。
    fn 壊れた_exif_は画素の本体が壊れていても先に誤りとして返る() {
        let mut bytes = gray_with_orientation(9);
        // SOS（FF DA）の見出しの、成分の表の番号（長さ 2 + 成分の数 1 + 成分の番号 1 の次）を、無い表 3 にする。見出しは読めるが、画素の本体は読めない。
        let sos = bytes
            .windows(2)
            .position(|pair| pair == [0xFF, 0xDA])
            .expect("SOS がある");
        bytes[sos + 6] = 0x33;

        let result = decode_jpeg(&bytes, MAX_BYTES);

        assert!(
            matches!(&result, Err(Error::InvalidInput(m)) if m.contains("EXIF")),
            "{result:?}"
        );
    }

    #[test]
    fn cmyk_の_jpeg_は対応していないので入力の誤りになる() {
        let planes = vec![vec![10], vec![20], vec![30], vec![40]];
        let bytes = jpeg((1, 1), &planes, &[]);

        let result = decode_jpeg(&bytes, MAX_BYTES);

        let Err(Error::InvalidInput(message)) = result else {
            panic!("入力の誤りになるはずです: {result:?}");
        };
        assert!(message.contains("対応していません"), "{message}");
    }

    #[test]
    fn ycck_の_jpeg_も対応していないので入力の誤りになる() {
        // Adobe の区画（APP14）。最後の 1 バイトが 2 なら YCCK。
        // Adobe の区画（APP14）。最後のバイトが 2 なら YCCK（CMYK の仲間）。
        let adobe = b"Adobe\0\x64\0\0\0\0\x02".to_vec();
        let planes = vec![vec![10], vec![20], vec![30], vec![40]];
        let bytes = jpeg((1, 1), &planes, &[(0xEE, adobe)]);

        let result = decode_jpeg(&bytes, MAX_BYTES);

        assert!(matches!(result, Err(Error::InvalidInput(m)) if m.contains("対応していません")));
    }

    #[test]
    fn 途中で切れた_jpeg_は入力の誤りになる() {
        let bytes = jpeg((3, 2), &[LEVELS.to_vec()], &[]);

        let result = decode_jpeg(&bytes[..bytes.len() / 2], MAX_BYTES);

        assert!(matches!(result, Err(Error::InvalidInput(_))));
    }

    #[test]
    fn 画素の上限を超える_jpeg_は復号の前に断る() {
        // 24×16 画素 × 4 バイト = 1536 バイト。1536 は通り、1535 は断る。
        let bytes = jpeg((3, 2), &[LEVELS.to_vec()], &[]);

        let result = decode_jpeg(&bytes, 1535);

        assert!(matches!(result, Err(Error::InvalidInput(m)) if m.contains("大きすぎ")));
        assert!(decode_jpeg(&bytes, 1536).is_ok());
    }
}
