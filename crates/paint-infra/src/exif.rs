// JPEG の EXIF（APP1）から、向き（Orientation）だけを読む。ほかの項目は読まない。
use paint_usecase::Orientation;
use paint_usecase::error::Error;

// EXIF の区画の先頭の印。
const EXIF_HEADER: &[u8] = b"Exif\0\0";
// Orientation のタグの番号。
const ORIENTATION_TAG: u16 = 0x0112;

// TIFF の中身（EXIF の印の後ろ）と、バイト順。
struct Tiff<'a> {
    big: bool,
    bytes: &'a [u8],
}

impl Tiff<'_> {
    fn long(&self, at: usize) -> Option<u32> {
        let raw: [u8; 4] = self.bytes.get(at..)?.get(..4)?.try_into().ok()?;
        Some(if self.big {
            u32::from_be_bytes(raw)
        } else {
            u32::from_le_bytes(raw)
        })
    }

    fn short(&self, at: usize) -> Option<u16> {
        let raw: [u8; 2] = self.bytes.get(at..)?.get(..2)?.try_into().ok()?;
        Some(if self.big {
            u16::from_be_bytes(raw)
        } else {
            u16::from_le_bytes(raw)
        })
    }
}

/// JPEG のバイト列から、EXIF の向きを読む。EXIF が無い、または向きの項目が無ければ `Normal`。
/// # Errors
/// EXIF があるのに壊れているとき（バイト順の印・先頭の 42・項目の並びが読めない、向きの型や数が違う、向きが 1〜8 の外）。黙って無視せず、入力の誤りにする。
pub fn orientation(jpeg: &[u8]) -> Result<Orientation, Error> {
    let Some(body) = exif_body(jpeg) else {
        return Ok(Orientation::Normal);
    };
    let big = match body.get(..2) {
        Some(b"II") => false,
        Some(b"MM") => true,
        _ => return Err(broken("バイト順の印がありません")),
    };
    let tiff = Tiff { big, bytes: body };
    if tiff.short(2) != Some(42) {
        return Err(broken("先頭の 42 がありません"));
    }
    let first = tiff
        .long(4)
        .and_then(|offset| usize::try_from(offset).ok())
        .ok_or_else(|| broken("項目の場所を読めません"))?;
    let count = tiff
        .short(first)
        .ok_or_else(|| broken("項目の数を読めません"))?;

    for index in 0..usize::from(count) {
        let entry = first + 2 + index * 12;
        let tag = tiff
            .short(entry)
            .ok_or_else(|| broken("項目が途中で切れています"))?;
        if tag == ORIENTATION_TAG {
            return entry_orientation(&tiff, entry);
        }
    }
    Ok(Orientation::Normal)
}

// 向きの項目（12 バイト）を読む。型は SHORT（3）、数は 1、値は 1〜8。
fn entry_orientation(tiff: &Tiff, entry: usize) -> Result<Orientation, Error> {
    let kind = tiff.short(entry + 2);
    let count = tiff.long(entry + 4);
    let value = tiff
        .short(entry + 8)
        .ok_or_else(|| broken("向きの項目が途中で切れています"))?;
    if kind != Some(3) || count != Some(1) {
        return Err(broken("向きの型か数が違います"));
    }
    Orientation::from_exif(value)
        .ok_or_else(|| broken(&format!("向きの値 {value} は 1〜8 の外です")))
}

// 最初の EXIF の区画（APP1）の、印の後ろ。SOS（画素の本体）か EOI に着くまでの区画を順にたどる。見つからなければ None。
fn exif_body(jpeg: &[u8]) -> Option<&[u8]> {
    let mut rest = jpeg.get(2..)?;
    loop {
        let [0xFF, marker, high, low, ..] = rest else {
            return None;
        };
        if matches!(marker, 0xD9 | 0xDA) {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        let body = rest.get(4..length + 2)?;
        if *marker == 0xE1 && body.starts_with(EXIF_HEADER) {
            return body.get(EXIF_HEADER.len()..);
        }
        rest = rest.get(length + 2..)?;
    }
}

// EXIF が壊れているときの誤り（入力の誤り、終了コード2）。
fn broken(reason: &str) -> Error {
    Error::InvalidInput(format!("JPEG の EXIF が壊れています: {reason}"))
}

#[cfg(test)]
mod tests {
    use super::orientation;
    use crate::test_jpeg::{exif_body, jpeg};
    use paint_usecase::Orientation;
    use paint_usecase::error::Error;

    // EXIF の区画を持つ JPEG（1 ブロックの灰色）。
    fn with_exif(body: Vec<u8>) -> Vec<u8> {
        jpeg((1, 1), &[vec![100]], &[(0xE1, body)])
    }

    #[test]
    fn exif_が無ければ向きは_1() {
        let bytes = jpeg((1, 1), &[vec![100]], &[]);

        assert_eq!(orientation(&bytes), Ok(Orientation::Normal));
    }

    #[test]
    fn exif_の向きを小さい順のバイト順でも大きい順でも読める() {
        for big in [false, true] {
            let bytes = with_exif(exif_body(6, big));

            assert_eq!(orientation(&bytes), Ok(Orientation::Rotate90), "big={big}");
        }
    }

    #[test]
    fn 向きの項目が無い_exif_は向き_1_になる() {
        // IFD0 の項目の数を 0 にする（印 6 + バイト順 2 + 42 の 2 + 場所 4 = 14 バイト目から数 2 バイト）。
        let mut body = exif_body(6, false);
        body[14] = 0;

        assert_eq!(orientation(&with_exif(body)), Ok(Orientation::Normal));
    }

    #[test]
    fn exif_より前に_xmp_の_app1_があっても_exif_を読む() {
        let xmp = b"http://ns.adobe.com/xap/1.0/\0<x/>".to_vec();
        let bytes = jpeg(
            (1, 1),
            &[vec![100]],
            &[(0xE1, xmp), (0xE1, exif_body(3, true))],
        );

        assert_eq!(orientation(&bytes), Ok(Orientation::Rotate180));
    }

    #[test]
    fn 向きが_1_から_8_の外なら明確な誤りにする() {
        for value in [0, 9, 300] {
            let result = orientation(&with_exif(exif_body(value, false)));

            let Err(Error::InvalidInput(message)) = result else {
                panic!("入力の誤りになるはずです: {result:?}");
            };
            assert!(
                message.contains("EXIF") && message.contains("1〜8"),
                "{message}"
            );
        }
    }

    #[test]
    fn バイト順の印が壊れた_exif_は誤りにする() {
        let mut body = exif_body(6, false);
        body[6] = b'X';

        let result = orientation(&with_exif(body));

        assert!(matches!(result, Err(Error::InvalidInput(m)) if m.contains("バイト順")));
    }

    #[test]
    fn 先頭の_42_が違う_exif_は誤りにする() {
        let mut body = exif_body(6, false);
        body[8] = 43;

        let result = orientation(&with_exif(body));

        assert!(matches!(result, Err(Error::InvalidInput(m)) if m.contains("42")));
    }

    #[test]
    fn 項目の途中で切れた_exif_は誤りにする() {
        let mut body = exif_body(6, false);
        body.truncate(20);

        let result = orientation(&with_exif(body));

        assert!(matches!(result, Err(Error::InvalidInput(m)) if m.contains("EXIF")));
    }

    #[test]
    fn 向きの型が_short_でなければ誤りにする() {
        // 型は、印 6 + TIFF の見出し 8 + 項目の数 2 + タグ 2 = 18 バイト目。
        let mut body = exif_body(6, false);
        body[18] = 4;

        let result = orientation(&with_exif(body));

        assert!(matches!(result, Err(Error::InvalidInput(m)) if m.contains("型")));
    }
}
