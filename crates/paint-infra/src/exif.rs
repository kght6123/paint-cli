// JPEG の EXIF（APP1）から、向き（Orientation）だけを読む。ほかの項目は読まない。
// use は他のクレートの名前を使えるようにする。paint-infra は paint-domain に直接つながらないので、向きの型は usecase を通して使う。
use paint_usecase::Orientation;
use paint_usecase::error::Error;

// EXIF の区画の先頭の印。
// const は、プログラムの間ずっと変わらない値。&[u8] はバイトの並びを借りた型。b"..." はバイト列のリテラルで、\0 は値 0 のバイト。
const EXIF_HEADER: &[u8] = b"Exif\0\0";
// Orientation のタグの番号。
// 0x0112 は 16 進数の書き方（10 進で 274）。u16 は 16 ビットの符号なしの整数。
const ORIENTATION_TAG: u16 = 0x0112;

// EXIF の ColorSpace の項目の場所。IFD0 の ExifIFD（0x8769）が指す先の IFD に、ColorSpace（0xA001）がある。
// 0x8769 は ExifIFD への指し手のタグ番号（16 進数）。
const EXIF_POINTER_TAG: u16 = 0x8769;
// 0xA001 は ColorSpace のタグ番号。
const COLOR_SPACE_TAG: u16 = 0xA001;

// TIFF の中身（EXIF の印の後ろ）と、バイト順。
// 'a は、借りた値がいつまで生きるかの名前（ライフタイム）。bytes は借りたバイト列なので、Tiff は元のバイト列より長く生きられない。
struct Tiff<'a> {
    big: bool,
    bytes: &'a [u8],
}

// '_ は、ライフタイムをコンパイラにおまかせする印。
impl Tiff<'_> {
    // &self は自分を借りる（読むだけ）。Option<u32> は、読めた（Some）か、範囲の外で読めない（None）か。
    fn long(&self, at: usize) -> Option<u32> {
        // get(at..) は at から後ろのスライスを返す（範囲の外なら None）。? は None ならその場で関数を抜けて None を返す。
        // try_into() は、スライスを長さ 4 の配列に変える（長さが違えば Err）。.ok() は Err を None にする。
        let raw: [u8; 4] = self.bytes.get(at..)?.get(..4)?.try_into().ok()?;
        // Some(...) は値がある印。from_be_bytes は大きい順（先頭が上位）、from_le_bytes は小さい順のバイトを 1 つの数にする。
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
// Result<Orientation, Error> は、成功なら向き、失敗なら Error。
pub fn orientation(jpeg: &[u8]) -> Result<Orientation, Error> {
    // let 形 = 値 else { } は、形が合うときだけ変数に入れ、合わなければ else の中で必ず抜ける。ここでは EXIF が無ければ Ok(Normal) を返す。
    let Some(body) = exif_body(jpeg) else {
        return Ok(Orientation::Normal);
    };
    // ..2 は先頭から 2 つ。Some(b"II") は「2 バイトが II のとき」というパターン。_ は残り全部。match も式で、値を返す。return は関数をここで終える。
    let big = match body.get(..2) {
        Some(b"II") => false,
        Some(b"MM") => true,
        _ => return Err(broken("バイト順の印がありません")),
    };
    // Tiff { big, bytes: body } は構造体を作る。big だけ書くと、同じ名前の変数 big を入れる（big: big の省略）。
    let tiff = Tiff { big, bytes: body };
    // Option 同士を != で比べる。値が無い（None）ときも、42 でないので true になる。
    if tiff.short(2) != Some(42) {
        return Err(broken("先頭の 42 がありません"));
    }
    // and_then(|x| ...) は、Some のときだけ中の値を使って次の計算をする（|x| 式 はクロージャ、その場で書く無名関数）。
    // ok_or_else(|| ...) は、None のときだけ誤りを作って Err にする。? はその Err で関数を抜ける。
    let first = tiff
        .long(4)
        .and_then(|offset| usize::try_from(offset).ok())
        .ok_or_else(|| broken("項目の場所を読めません"))?;
    // usize::from(x) は、u16 を usize に広げる。3 行に分けて書いているのは、rustfmt の整形。
    let count = usize::from(
        tiff.short(first)
            .ok_or_else(|| broken("項目の数を読めません"))?,
    );
    // 項目の並び（count 個 × 12 バイト）が、全部収まっているかを、最初に 1 回だけ確かめる。
    // first.checked_add(2) は、あふれたら None。.ok_or_else(|| ...) で None を誤りにし、? で関数を抜ける。
    let start = first
        .checked_add(2)
        .ok_or_else(|| broken("項目の場所が大きすぎます"))?;
    // count.checked_mul(12) の結果（Option）に .and_then(|length| ...) をつなぐ。足し算があふれても None になる。
    let end = count
        .checked_mul(12)
        .and_then(|length| start.checked_add(length))
        .ok_or_else(|| broken("項目の場所が大きすぎます"))?;
    // body.len() は EXIF のバイト数。項目の並びの終わりが、それより後ろなら、切れている。return Err(...) は、ここで関数を終えて誤りを返す。
    if end > body.len() {
        return Err(broken("項目が途中で切れています"));
    }

    for index in 0..count {
        // ここまでで end が body.len() 以内と分かっているので、この足し算はあふれない。
        let entry = start + index * 12;
        let tag = tiff
            .short(entry)
            .ok_or_else(|| broken("項目が途中で切れています"))?;
        if tag == ORIENTATION_TAG {
            return entry_orientation(&tiff, entry);
        }
    }
    Ok(Orientation::Normal)
}

/// JPEG の EXIF の ColorSpace（1 は sRGB、0xFFFF は未校正）。EXIF か項目が無い・読めないときは `None`（壊れた EXIF は `orientation` が断る）。
// #[must_use] は、戻り値を捨てると警告が出る指示。Option<u16> は、値がある（Some）か、無い（None）か。
#[must_use]
pub fn color_space(jpeg: &[u8]) -> Option<u16> {
    // exif_body は EXIF の区画の中身（TIFF）を返す。? は、None ならその場で None を返す。
    let body = exif_body(jpeg)?;
    // バイト順の印。match の腕の b"II" は、2 バイトのバイト列と比べる形。_ は残り全部で、読めないので None を返す。
    let big = match body.get(..2)? {
        b"II" => false,
        b"MM" => true,
        _ => return None,
    };
    let tiff = Tiff { big, bytes: body };
    // IFD0（最初の項目の並び）の場所は、4 バイト目の 4 バイト。usize::try_from(x).ok()? は、入りきらなければ None で抜ける。
    let ifd0 = usize::try_from(tiff.long(4)?).ok()?;
    // IFD0 の中から ExifIFD への指し手（0x8769）の項目を探し、その値（8 バイト目の 4 バイト）が指す先の IFD に ColorSpace（0xA001）がある。
    let pointer = entry_of(&tiff, ifd0, EXIF_POINTER_TAG)?;
    // checked_add(8) は、足してあふれたら None（orientation と同じく、巨大な場所で落ちない）。
    let exif_ifd = usize::try_from(tiff.long(pointer.checked_add(8)?)?).ok()?;
    let entry = entry_of(&tiff, exif_ifd, COLOR_SPACE_TAG)?;
    // 値は SHORT（2 バイト）で、項目の 8 バイト目に左づめで入る（どちらのバイト順でも同じ位置）。最後の式が戻り値。
    // 値の場所も、あふれたら None。
    tiff.short(entry.checked_add(8)?)
}

// IFD（項目の数 2 バイト＋項目 12 バイトずつ）から、タグの合う項目の場所を探す。見つからなければ None。
// &Tiff は借りた Tiff（'_ は省略）。
fn entry_of(tiff: &Tiff, ifd: usize, tag: u16) -> Option<usize> {
    // usize::from(x) は、u16 を usize に広げる。短い値を読めなければ ? で None。
    let count = usize::from(tiff.short(ifd)?);
    // (0..count) は 0 から count 未満の範囲。map で各番号を項目の場所に変え、find で、タグが合う最初のものを探す。
    // |&entry| は、借りた値から中身を取り出す書き方。tiff.short(entry) == Some(tag) は、読めて、しかもタグが同じか。
    // 項目の並びの始まり（項目の数の 2 バイトの後ろ）。
    let first = ifd.checked_add(2)?;
    // find_map は、各番号に式を当てて、最初に Some になった値を返す。式の中の ? は、None ならその番号を飛ばす（式から None を返す）。checked_mul(12) は、掛けてあふれたら None。
    (0..count).find_map(|index| {
        let entry = first.checked_add(index.checked_mul(12)?)?;
        (tiff.short(entry)? == tag).then_some(entry)
    })
}

// 向きの項目（12 バイト）を読む。型は SHORT（3）、数は 1、値は 1〜8。
// &Tiff は借りた Tiff。Tiff<'_> の '_ は省略してある。
fn entry_orientation(tiff: &Tiff, entry: usize) -> Result<Orientation, Error> {
    let kind = tiff.short(entry + 2);
    let count = tiff.long(entry + 4);
    let value = tiff
        .short(entry + 8)
        .ok_or_else(|| broken("向きの項目が途中で切れています"))?;
    // || は「または」。
    if kind != Some(3) || count != Some(1) {
        return Err(broken("向きの型か数が違います"));
    }
    // 最後の式が戻り値。format! は文字列を作るマクロで、{value} は変数 value をそのまま埋める。&format!(...) は、その文字列を借りて渡す。
    Orientation::from_exif(value)
        .ok_or_else(|| broken(&format!("向きの値 {value} は 1〜8 の外です")))
}

// 最初の EXIF の区画（APP1）の、印の後ろ。SOS（画素の本体）か EOI に着くまでの区画を順にたどる。見つからなければ None。
fn exif_body(jpeg: &[u8]) -> Option<&[u8]> {
    let mut rest = jpeg.get(2..)?;
    loop {
        // 詰め物の 0xFF を除いた並びを、新しい変数 marked に入れる。以降は rest ではなく marked を読む。
        let marked = without_padding(rest);
        let [0xFF, marker, high, low, ..] = marked else {
            return None;
        };
        if matches!(marker, 0xD9 | 0xDA) {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        let body = marked.get(4..length + 2)?;
        if *marker == 0xE1 && body.starts_with(EXIF_HEADER) {
            return body.get(EXIF_HEADER.len()..);
        }
        rest = marked.get(length + 2..)?;
    }
}

// 区画の前の詰め物の 0xFF（FF FF E1 のように続く）を読み飛ばして、印の 0xFF から始まる並びにする。
// 戻り値の &[u8] は、引数 bytes の一部を借りたスライス（ライフタイムは省略）。
pub(crate) fn without_padding(bytes: &[u8]) -> &[u8] {
    // .take_while(|&&byte| 条件) は、条件が true の間だけ取り出す。|&&byte| は、借りた値の借り（&&u8）から中身を取り出すパターン。.count() は個数。
    let fills = bytes.iter().take_while(|&&byte| byte == 0xFF).count();
    // .saturating_sub(1) は、1 引いて、0 より小さくなるときは 0 にする。.unwrap_or_default() は、None のとき既定の値（空のスライス）にする。
    bytes.get(fills.saturating_sub(1)..).unwrap_or_default()
}

// EXIF が壊れているときの誤り（入力の誤り、終了コード2）。
// &str は借りた文字列。Error::InvalidInput は入力の誤り（終了コード 2）。
fn broken(reason: &str) -> Error {
    Error::InvalidInput(format!("JPEG の EXIF が壊れています: {reason}"))
}

#[cfg(test)]
mod tests {
    use super::{color_space, orientation};
    use crate::test_jpeg::{exif_body, jpeg};
    use paint_usecase::Orientation;
    use paint_usecase::error::Error;

    // EXIF の区画を持つ JPEG（1 ブロックの灰色）。
    // jpeg(...) は test_jpeg.rs の補助。(1, 1) は 1×1 ブロック、&[vec![100]] は成分 1 つの値、&[(0xE1, body)] は SOI の直後に入れる区画。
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
        // 配列の中の bool を順に取り出して、2 つのバイト順を試す。
        for big in [false, true] {
            let bytes = with_exif(exif_body(6, big));

            assert_eq!(orientation(&bytes), Ok(Orientation::Rotate90), "big={big}");
        }
    }

    #[test]
    fn 向きの項目が無い_exif_は向き_1_になる() {
        // IFD0 の項目の数を 0 にする（印 6 + バイト順 2 + 42 の 2 + 場所 4 = 14 バイト目から数 2 バイト）。
        let mut body = exif_body(6, false);
        // body[n] は n 番目のバイト。添字は 0 から数える。ここでは、項目の数の下位バイトを 0 にする。
        body[14] = 0;

        assert_eq!(orientation(&with_exif(body)), Ok(Orientation::Normal));
    }

    #[test]
    fn exif_より前に_xmp_の_app1_があっても_exif_を読む() {
        // 区画は、先頭の印で種類が分かる。これは XMP（EXIF ではない）の APP1。
        let xmp = b"http://ns.adobe.com/xap/1.0/\0<x/>".to_vec();
        let bytes = jpeg(
            (1, 1),
            &[vec![100]],
            &[(0xE1, xmp), (0xE1, exif_body(3, true))],
        );

        assert_eq!(orientation(&bytes), Ok(Orientation::Rotate180));
    }

    #[test]
    // 1..=3 は 1 から 3 を含む範囲。bytes.insert(2, 0xFF) は、2 番目の位置に 1 バイト差し込む。assert_eq! の最後の文字列は、失敗したときの説明。
    fn 区画の前に詰め物の_ff_があっても向きを読める() {
        for padding in 1..=3 {
            let mut bytes = with_exif(exif_body(6, false));
            // SOI（2 バイト）の直後に、詰め物の 0xFF を足す。
            for _ in 0..padding {
                bytes.insert(2, 0xFF);
            }

            assert_eq!(
                orientation(&bytes),
                Ok(Orientation::Rotate90),
                "{padding} 個"
            );
        }
    }

    #[test]
    fn color_space_は項目の場所が巨大でも落ちずに_none_にする() {
        // IFD0 の場所（10 番目から 4 バイト）を最大にした EXIF と、ExifIFD への指し手の値（24 番目から 4 バイト）を最大にした EXIF。
        let mut ifd0 = exif_body(6, false);
        ifd0[10..14].copy_from_slice(&[0xFF; 4]);
        let mut pointer = exif_body(6, false);
        pointer[16..18].copy_from_slice(&[0x69, 0x87]);
        pointer[24..28].copy_from_slice(&[0xFF; 4]);

        assert_eq!(color_space(&with_exif(ifd0)), None);
        assert_eq!(color_space(&with_exif(pointer)), None);
    }

    #[test]
    // body[10..14] は 10 番目から 4 バイトのスライス。.copy_from_slice(&[0xFF; 4]) は、そこへ 0xFF を 4 個上書きする。
    fn 項目の場所が巨大でも落ちずに誤りにする() {
        // 項目の場所（印 6 + バイト順 2 + 42 の 2 = 10 バイト目から 4 バイト）を最大にする。
        let mut body = exif_body(6, false);
        body[10..14].copy_from_slice(&[0xFF; 4]);

        let result = orientation(&with_exif(body));

        assert!(matches!(result, Err(Error::InvalidInput(m)) if m.contains("EXIF")));
    }

    #[test]
    // body.truncate(n) は、先頭の n バイトだけ残す。
    fn 向きの項目が十バイトで切れた_exif_は誤りにする() {
        // 項目は TIFF の 10 バイト目から 12 バイト（印 6 + 10 = 16 バイト目から）。10 バイトだけ残す。
        let mut body = exif_body(6, false);
        body.truncate(6 + 10 + 10);

        let result = orientation(&with_exif(body));

        assert!(matches!(result, Err(Error::InvalidInput(m)) if m.contains("EXIF")));
    }

    #[test]
    // body[14] = 2; は、14 番目のバイト（項目の数の下位）を 2 にする。
    fn 向きより後ろの項目が二バイトで切れた_exif_も誤りにする() {
        // 項目の数を 2 にして、向きの項目の後ろに 2 バイトだけ残す（向きは先頭なので、先に見つかる）。
        let mut body = exif_body(6, false);
        body[14] = 2;
        body.truncate(6 + 10 + 12 + 2);

        let result = orientation(&with_exif(body));

        assert!(matches!(result, Err(Error::InvalidInput(m)) if m.contains("EXIF")));
    }

    #[test]
    fn 向きが_1_から_8_の外なら明確な誤りにする() {
        for value in [0, 9, 300] {
            let result = orientation(&with_exif(exif_body(value, false)));

            // let 形 = 値 else { } は、形が合わなければ else で抜ける。ここでは panic! で落とす。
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

        // matches!(値, 形 if 条件) は、形に当てはまり、さらに条件も満たすときだけ true。m は誤りの中の文字。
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
