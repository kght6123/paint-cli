// 入力画像（PNG・JPEG）が sRGB と確認できるかを調べる（DESIGN §4「非 sRGB の入力は警告を出す」）。色は変換しない。確認できないときの理由だけを返す。
use crate::exif::color_space;
use crate::input_codec::{JPEG_MAGIC, PNG_MAGIC};
use png::Decoder;
use std::io::Cursor;

// ICC プロファイルの見出しは 128 バイト。色空間（RGB など）は 16〜20 バイト目、タグの表は 128 バイト目から（数が 4 バイト、1 つ 12 バイト）。
const ICC_HEADER_LEN: usize = 128;
// 原色のタグ（赤・緑・青）と、sRGB の値（D50 に合わせた XYZ。ICC の sRGB プロファイルの値）。
const SRGB_PRIMARIES: [(&[u8; 4], [f64; 3]); 3] = [
    (b"rXYZ", [0.4360, 0.2225, 0.0139]),
    (b"gXYZ", [0.3851, 0.7169, 0.0971]),
    (b"bXYZ", [0.1431, 0.0606, 0.7141]),
];
// gAMA と cHRM の sRGB の値（PNG の規格が sRGB の代わりに書くと決めた値。白・赤・緑・青の x, y）。
const SRGB_GAMMA: f32 = 0.45455;
const SRGB_CHRM: [(f32, f32); 4] = [(0.3127, 0.3290), (0.64, 0.33), (0.30, 0.60), (0.15, 0.06)];
// JPEG の ICC の区画（APP2）の先頭の印。
const ICC_SIGNATURE: &[u8] = b"ICC_PROFILE\0";
// EXIF の ColorSpace: 1 は sRGB、0xFFFF は未校正（Adobe RGB などのことがある）。
const EXIF_SRGB: u16 = 1;
const EXIF_UNCALIBRATED: u16 = 0xFFFF;

/// 入力のバイト列が sRGB と確認できなければ、その理由を返す。確認できる・何も書かれていない・PNG でも JPEG でもないときは `None`。
/// 何も書かれていない画像は、書かれた情報が無いだけで非 sRGB の証拠が無いので、警告しない（Web の慣習どおり sRGB として扱う）。
#[must_use]
pub fn non_srgb_reason(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(PNG_MAGIC) {
        return png_reason(bytes);
    }
    if bytes.starts_with(JPEG_MAGIC) {
        return jpeg_reason(bytes);
    }
    None
}

// PNG の規格の優先順（cICP → iCCP → sRGB → gAMA と cHRM）で、最初に見つかったものだけで決める。読めない PNG は、画素を読む側が断るので、ここでは黙る。
fn png_reason(bytes: &[u8]) -> Option<String> {
    let reader = Decoder::new(Cursor::new(bytes)).read_info().ok()?;
    let info = reader.info();
    if let Some(code) = info.coding_independent_code_points {
        // 原色 1 は BT.709（sRGB と同じ）、伝達特性 13 は sRGB。
        let srgb = code.color_primaries == 1 && code.transfer_function == 13;
        return (!srgb).then(|| {
            format!(
                "cICP の原色が {}・伝達特性が {} で、sRGB（原色 1・伝達特性 13）ではありません",
                code.color_primaries, code.transfer_function
            )
        });
    }
    if let Some(profile) = &info.icc_profile {
        return icc_reason(profile);
    }
    if info.srgb.is_some() {
        return None;
    }
    match (info.gama_chunk, info.chrm_chunk) {
        (None, None) => None,
        (Some(gamma), Some(chrm)) if gamma_is_srgb(gamma.into_value()) && chrm_is_srgb(&chrm) => {
            None
        }
        _ => Some("gAMA と cHRM が、そろって sRGB の値であるとは確認できません".to_string()),
    }
}

fn gamma_is_srgb(gamma: f32) -> bool {
    near(gamma, SRGB_GAMMA, 0.001)
}

fn chrm_is_srgb(chrm: &png::SourceChromaticities) -> bool {
    let points = [chrm.white, chrm.red, chrm.green, chrm.blue];
    points.iter().zip(SRGB_CHRM).all(|(point, want)| {
        near(point.0.into_value(), want.0, 0.001) && near(point.1.into_value(), want.1, 0.001)
    })
}

fn near(value: f32, want: f32, tolerance: f32) -> bool {
    (value - want).abs() <= tolerance
}

// JPEG は ICC（APP2）を優先し、無ければ EXIF の ColorSpace を見る。どちらも無ければ黙る。
fn jpeg_reason(bytes: &[u8]) -> Option<String> {
    if let Some(profile) = jpeg_icc_profile(bytes) {
        return icc_reason(&profile);
    }
    match color_space(bytes) {
        None | Some(EXIF_SRGB) => None,
        Some(EXIF_UNCALIBRATED) => Some(
            "EXIF の ColorSpace が未校正（0xFFFF）です。Adobe RGB などの可能性があります"
                .to_string(),
        ),
        Some(other) => Some(format!(
            "EXIF の ColorSpace が {other} で、sRGB（1）ではありません"
        )),
    }
}

// APP2 の ICC の区画を、番号の順につないだプロファイル。区画は、印（12 バイト）・何番目・全部でいくつ（各 1 バイト）・断片。SOS か EOI の前までを順にたどる。
fn jpeg_icc_profile(jpeg: &[u8]) -> Option<Vec<u8>> {
    let mut parts: Vec<(u8, &[u8])> = Vec::new();
    let mut rest = jpeg.get(2..)?;
    while let [0xFF, marker, high, low, ..] = rest {
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        if matches!(marker, 0xD9 | 0xDA) || length < 2 {
            break;
        }
        let body = rest.get(4..length + 2).unwrap_or_default();
        if *marker == 0xE2 && body.starts_with(ICC_SIGNATURE) {
            let after = body.get(ICC_SIGNATURE.len()..).unwrap_or_default();
            if let [index, _total, data @ ..] = after {
                parts.push((*index, data));
            }
        }
        rest = rest.get(length + 2..).unwrap_or_default();
    }
    parts.sort_by_key(|part| part.0);
    (!parts.is_empty()).then(|| {
        parts
            .iter()
            .flat_map(|part| part.1.iter().copied())
            .collect()
    })
}

// ICC プロファイルが、RGB で、原色（rXYZ・gXYZ・bXYZ）が sRGB と合うかを見る。伝達特性（曲線）は見ない。原色を持たないプロファイル（LUT 型など）は、確認できないとして警告する。
fn icc_reason(profile: &[u8]) -> Option<String> {
    if profile.get(16..20) != Some(b"RGB ") {
        return Some("ICC プロファイルの色空間が RGB ではありません".to_string());
    }
    let matches = SRGB_PRIMARIES.iter().all(|(name, want)| {
        icc_xyz(profile, name)
            .is_some_and(|got| got.iter().zip(want).all(|(a, b)| (a - b).abs() <= 0.005))
    });
    (!matches).then(|| {
        "ICC プロファイルの原色が sRGB と一致しません（原色を読めない場合を含みます）".to_string()
    })
}

// タグの表から名前の合うタグを探し、XYZ 型（印 4・予約 4・s15Fixed16 が 3 つ）の 3 つの値を返す。
fn icc_xyz(profile: &[u8], name: &[u8; 4]) -> Option<[f64; 3]> {
    let count = usize::try_from(be32(profile, ICC_HEADER_LEN)?).ok()?;
    for index in 0..count {
        let entry = ICC_HEADER_LEN + 4 + index * 12;
        if profile.get(entry..entry + 4)? != name {
            continue;
        }
        let at = usize::try_from(be32(profile, entry + 4)?).ok()?;
        let data = profile.get(at..at.checked_add(20)?)?;
        let fixed = |offset: usize| {
            be32(data, offset).map(|raw| f64::from(i32::from_be_bytes(raw.to_be_bytes())) / 65536.0)
        };
        return (data.get(..4)? == b"XYZ ").then_some([fixed(8)?, fixed(12)?, fixed(16)?]);
    }
    None
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let raw: [u8; 4] = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_be_bytes(raw))
}

#[cfg(test)]
mod tests {
    use super::non_srgb_reason;
    use crate::test_jpeg::jpeg;
    use png::{
        BitDepth, ColorType, Encoder, Info, ScaledFloat, SourceChromaticities, SrgbRenderingIntent,
    };
    use std::borrow::Cow;

    // sRGB の原色（D50 に合わせた ICC の値）と、Display P3 の原色。どれも公開されている規格の数値。
    const SRGB: [[f64; 3]; 3] = [
        [0.4360, 0.2225, 0.0139],
        [0.3851, 0.7169, 0.0971],
        [0.1431, 0.0606, 0.7141],
    ];
    const P3: [[f64; 3]; 3] = [
        [0.5151, 0.2412, -0.0011],
        [0.2920, 0.6922, 0.0419],
        [0.1571, 0.0666, 0.7841],
    ];

    const SRGB_CHRM: [(f32, f32); 4] = [(0.3127, 0.3290), (0.64, 0.33), (0.30, 0.60), (0.15, 0.06)];

    // 原色だけを持つ最小の ICC プロファイル（128 バイトの見出し＋タグの表＋XYZ 3 つ）。space は色空間の 4 文字、primaries が None ならタグを持たない。
    fn icc(space: &[u8; 4], primaries: Option<[[f64; 3]; 3]>) -> Vec<u8> {
        let mut profile = vec![0; 128];
        profile[16..20].copy_from_slice(space);
        let rows = primaries.map_or(Vec::new(), |rows| rows.to_vec());
        profile.extend((rows.len() as u32).to_be_bytes());
        for (index, name) in [b"rXYZ", b"gXYZ", b"bXYZ"]
            .iter()
            .take(rows.len())
            .enumerate()
        {
            profile.extend(name.iter());
            profile.extend((128 + 4 + 36 + index as u32 * 20).to_be_bytes());
            profile.extend(20u32.to_be_bytes());
        }
        for row in &rows {
            profile.extend(b"XYZ \0\0\0\0");
            for value in row {
                profile.extend(((value * 65536.0).round() as i32).to_be_bytes());
            }
        }
        profile
    }

    // 1×1 の灰色の PNG。info に付けた情報（ICC・gAMA・cHRM）と、sRGB の印を、そのまま書く。
    fn png_with(info: Info<'static>, srgb: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = Encoder::with_info(&mut out, info).expect("情報は書ける");
        if srgb {
            encoder.set_source_srgb(SrgbRenderingIntent::Perceptual);
        }
        let mut writer = encoder.write_header().expect("見出しは書ける");
        writer.write_image_data(&[128]).expect("画素は書ける");
        writer.finish().expect("終わりは書ける");
        out
    }

    fn plain_info() -> Info<'static> {
        let mut info = Info::with_size(1, 1);
        info.color_type = ColorType::Grayscale;
        info.bit_depth = BitDepth::Eight;
        info
    }

    fn with_profile(profile: Vec<u8>) -> Vec<u8> {
        let mut info = plain_info();
        info.icc_profile = Some(Cow::Owned(profile));
        png_with(info, false)
    }

    fn with_gamma_chromaticities(gamma: f32, chrm: Option<[(f32, f32); 4]>) -> Vec<u8> {
        let mut info = plain_info();
        info.source_gamma = Some(ScaledFloat::new(gamma));
        info.source_chromaticities = chrm
            .map(|[white, red, green, blue]| SourceChromaticities::new(white, red, green, blue));
        png_with(info, false)
    }

    // PNG のチャンク 1 つ（長さ・名前・中身・CRC）を、IHDR の直後に差し込む。CRC は、名前と中身にかける CRC-32。
    fn with_chunk(png: &[u8], name: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut crc = u32::MAX;
        for byte in name.iter().chain(data) {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    crc >> 1 ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        let mut chunk = (data.len() as u32).to_be_bytes().to_vec();
        chunk.extend(name);
        chunk.extend(data);
        chunk.extend((!crc).to_be_bytes());
        // 署名 8 バイト + IHDR（長さ 4・名前 4・中身 13・CRC 4）= 33 バイト目の後ろ。
        [&png[..33], &chunk, &png[33..]].concat()
    }

    // JPEG の APP2 の ICC の区画の中身（印・何番目・全部で何個・断片）。
    fn icc_segment(index: u8, total: u8, part: &[u8]) -> (u8, Vec<u8>) {
        (0xE2, [b"ICC_PROFILE\0", &[index, total][..], part].concat())
    }

    // EXIF（APP1）。IFD0 の ExifIFD への指し手から、ColorSpace だけを持つ IFD に行く（小さい順）。
    fn exif_color_space(value: u16) -> (u8, Vec<u8>) {
        let mut body = b"Exif\0\0II".to_vec();
        body.extend([42, 0, 8, 0, 0, 0]);
        body.extend([1, 0, 0x69, 0x87, 4, 0, 1, 0, 0, 0, 26, 0, 0, 0, 0, 0, 0, 0]);
        body.extend([1, 0, 0x01, 0xA0, 3, 0, 1, 0, 0, 0]);
        body.extend(value.to_le_bytes());
        body.extend([0, 0, 0, 0, 0, 0]);
        (0xE1, body)
    }

    fn gray_jpeg(extra: &[(u8, Vec<u8>)]) -> Vec<u8> {
        jpeg((1, 1), &[vec![100]], extra)
    }

    #[test]
    fn png_の_srgb_チャンクがあれば黙る() {
        assert_eq!(non_srgb_reason(&png_with(plain_info(), true)), None);
    }

    #[test]
    fn png_の何も書かれていない画像は黙る() {
        assert_eq!(non_srgb_reason(&png_with(plain_info(), false)), None);
    }

    #[test]
    fn png_の_icc_が_srgb_の原色なら黙り_別の原色なら警告する() {
        assert_eq!(
            non_srgb_reason(&with_profile(icc(b"RGB ", Some(SRGB)))),
            None
        );
        let reason = non_srgb_reason(&with_profile(icc(b"RGB ", Some(P3))));
        assert!(
            reason.as_ref().is_some_and(|text| text.contains("原色")),
            "{reason:?}"
        );
    }

    #[test]
    fn png_の_icc_が_rgb_でないか原色を持たなければ警告する() {
        assert!(non_srgb_reason(&with_profile(icc(b"GRAY", Some(SRGB)))).is_some());
        assert!(non_srgb_reason(&with_profile(icc(b"RGB ", None))).is_some());
        assert!(non_srgb_reason(&with_profile(vec![0; 10])).is_some());
    }

    #[test]
    fn png_の_gama_と_chrm_が_srgb_の値なら黙る() {
        let png = with_gamma_chromaticities(0.45455, Some(SRGB_CHRM));

        assert_eq!(non_srgb_reason(&png), None);
    }

    #[test]
    fn png_の_gama_と_chrm_が_srgb_と違うか片方だけなら警告する() {
        assert!(non_srgb_reason(&with_gamma_chromaticities(0.45455, None)).is_some());
        assert!(non_srgb_reason(&with_gamma_chromaticities(1.0, Some(SRGB_CHRM))).is_some());
        let mut p3 = SRGB_CHRM;
        p3[1] = (0.68, 0.32);
        assert!(non_srgb_reason(&with_gamma_chromaticities(0.45455, Some(p3))).is_some());
    }

    #[test]
    fn png_の_cicp_は_bt709_と_srgb_の伝達特性なら黙り_それ以外は警告する() {
        let plain = png_with(plain_info(), false);

        assert_eq!(
            non_srgb_reason(&with_chunk(&plain, b"cICP", &[1, 13, 0, 1])),
            None
        );
        let reason = non_srgb_reason(&with_chunk(&plain, b"cICP", &[12, 13, 0, 1]));
        assert!(
            reason.as_ref().is_some_and(|text| text.contains("cICP")),
            "{reason:?}"
        );
        assert!(non_srgb_reason(&with_chunk(&plain, b"cICP", &[1, 16, 0, 1])).is_some());
    }

    #[test]
    fn jpeg_の何も書かれていない画像は黙る() {
        assert_eq!(non_srgb_reason(&gray_jpeg(&[])), None);
    }

    #[test]
    fn jpeg_の_icc_が_srgb_の原色なら黙り_別の原色なら警告する() {
        let srgb = icc(b"RGB ", Some(SRGB));
        let p3 = icc(b"RGB ", Some(P3));

        assert_eq!(
            non_srgb_reason(&gray_jpeg(&[icc_segment(1, 1, &srgb)])),
            None
        );
        assert!(non_srgb_reason(&gray_jpeg(&[icc_segment(1, 1, &p3)])).is_some());
    }

    #[test]
    fn jpeg_の_icc_が複数の区画に分かれていても順番どおりにつないで読む() {
        let p3 = icc(b"RGB ", Some(P3));
        let (first, second) = p3.split_at(100);
        // 2 番目を先に置いても、番号の順につなぐ。
        let segments = [icc_segment(2, 2, second), icc_segment(1, 2, first)];

        assert!(non_srgb_reason(&gray_jpeg(&segments)).is_some());
        let srgb = icc(b"RGB ", Some(SRGB));
        let (first, second) = srgb.split_at(100);
        let segments = [icc_segment(2, 2, second), icc_segment(1, 2, first)];
        assert_eq!(non_srgb_reason(&gray_jpeg(&segments)), None);
    }

    #[test]
    fn jpeg_の_exif_の_colorspace_が_1_なら黙り_未校正かほかなら警告する() {
        assert_eq!(non_srgb_reason(&gray_jpeg(&[exif_color_space(1)])), None);
        let reason = non_srgb_reason(&gray_jpeg(&[exif_color_space(0xFFFF)]));
        assert!(
            reason
                .as_ref()
                .is_some_and(|text| text.contains("ColorSpace")),
            "{reason:?}"
        );
        assert!(non_srgb_reason(&gray_jpeg(&[exif_color_space(2)])).is_some());
    }

    #[test]
    fn jpeg_は_icc_があれば_exif_の_colorspace_より_icc_を優先する() {
        let srgb = icc(b"RGB ", Some(SRGB));
        let segments = [icc_segment(1, 1, &srgb), exif_color_space(0xFFFF)];

        assert_eq!(non_srgb_reason(&gray_jpeg(&segments)), None);
    }

    #[test]
    fn png_でも_jpeg_でもない中身と壊れた_png_は黙る() {
        assert_eq!(non_srgb_reason(b"GIF89a"), None);
        assert_eq!(non_srgb_reason(b""), None);
        assert_eq!(non_srgb_reason(b"\x89PNG\r\n\x1a\nxxxx"), None);
    }
}
