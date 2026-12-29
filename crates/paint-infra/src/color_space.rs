// 入力画像（PNG・JPEG）が sRGB と確認できるかを調べる（DESIGN §4「非 sRGB の入力は警告を出す」）。色は変換しない。確認できないときの理由だけを返す。
// 警告にするかどうかの表（上から順に見て、最初に当てはまった行で決める）:
//   PNG  cICP あり: 原色 1 かつ 伝達特性 13 なら黙る、それ以外は警告
//        iCCP あり: RGB で原色が sRGB と合えば黙る、それ以外は警告
//        sRGB あり: 黙る
//        gAMA / cHRM あり: 両方あって sRGB の値なら黙る、片方だけ・値が違うは警告
//        何も無い: 黙る（非 sRGB の証拠が無いので、Web の慣習どおり sRGB として扱う）
//   JPEG ICC（APP2）あり: PNG の iCCP と同じ
//        EXIF ColorSpace が 1 なら黙る、0xFFFF（未校正）とほかの値は警告
//        何も無い: 黙る
//   PNG でも JPEG でもない・読めない PNG: 黙る（読む側がエラーにする）
// use は、ほかのファイルの名前を使えるようにする（exif.rs の color_space は、EXIF の ColorSpace を読む関数）。
// without_padding は exif.rs の関数で、区画の前の詰め物の 0xFF を除く（JPEG の区画をたどるとき、EXIF と ICC で同じものを使う）。
use crate::exif::{color_space, without_padding};
// input_codec.rs の PNG と JPEG の先頭の印（pub(crate) は、同じクレートの中だけに見せる印）。
use crate::input_codec::{JPEG_MAGIC, PNG_MAGIC};
// png は外のクレート。Decoder は PNG の見出しと付属情報（チャンク）を読む部品。
// Limits は、png が使ってよいメモリの上限をまとめた設定。new_with_limits で Decoder に渡す。
use png::{Decoder, Limits};
// Cursor は、メモリ上のバイト列を「ファイルのように」読めるようにする。
use std::io::Cursor;

// const は、ずっと変わらない値。usize は、並びの場所や長さを表す整数。
// ICC プロファイルの見出しは 128 バイト。色空間（RGB など）は 16〜20 バイト目、タグの表は 128 バイト目から（数が 4 バイト、1 つ 12 バイト）。
const ICC_HEADER_LEN: usize = 128;
// [(&[u8; 4], [f64; 3]); 3] は「(4 バイトの名前, 3 つの小数) の組が 3 つ」の配列。b"rXYZ" は、4 バイトの文字（バイト列）。
// 原色のタグ（赤・緑・青）と、sRGB の値（D50 に合わせた XYZ。ICC の sRGB プロファイルの値）。
const SRGB_PRIMARIES: [(&[u8; 4], [f64; 3]); 3] = [
    (b"rXYZ", [0.4360, 0.2225, 0.0139]),
    (b"gXYZ", [0.3851, 0.7169, 0.0971]),
    (b"bXYZ", [0.1431, 0.0606, 0.7141]),
];
// f32 は 32 ビットの小数（png クレートが、この型で返す）。
// gAMA の sRGB の値（PNG の規格が sRGB の代わりに書くと決めた値）。
const SRGB_GAMMA: f32 = 0.45455;
// cHRM の sRGB の値（白・赤・緑・青の x, y）。
const SRGB_CHRM: [(f32, f32); 4] = [(0.3127, 0.3290), (0.64, 0.33), (0.30, 0.60), (0.15, 0.06)];
// png が iCCP を展開してよい大きさの上限（16MiB）。本物のプロファイルは数 MiB 以下。圧縮率の高い巨大な iCCP でも、これを超えたところで展開を止める（png の既定は 64MiB）。
// 16 << 20 は、16 を左へ 20 ビットずらす（16 × 2 の 20 乗 = 16MiB）。
const ICC_MAX_BYTES: usize = 16 << 20;
// JPEG の ICC の区画（APP2）の先頭の印。\0 は値 0 のバイト。
const ICC_SIGNATURE: &[u8] = b"ICC_PROFILE\0";
// EXIF の ColorSpace: 1 は sRGB、0xFFFF（16 進数。10 進で 65535）は未校正（Adobe RGB などのことがある）。
const EXIF_SRGB: u16 = 1;
const EXIF_UNCALIBRATED: u16 = 0xFFFF;

/// 入力のバイト列が sRGB と確認できなければ、その理由を返す。確認できる・何も書かれていない・PNG でも JPEG でもないときは `None`。
/// 何も書かれていない画像は、書かれた情報が無いだけで非 sRGB の証拠が無いので、警告しない（Web の慣習どおり sRGB として扱う）。
// #[must_use] は、戻り値を使わずに捨てると警告が出る指示。Option<String> は、理由の文がある（Some）か、無い（None）か。
#[must_use]
pub fn non_srgb_reason(bytes: &[u8]) -> Option<String> {
    // starts_with は、先頭が同じか。拡張子は見ない（input_codec.rs と同じ見分け方）。return は関数をここで終える。
    if bytes.starts_with(PNG_MAGIC) {
        return png_reason(bytes);
    }
    if bytes.starts_with(JPEG_MAGIC) {
        return jpeg_reason(bytes);
    }
    // どちらでもなければ、調べない（読む側が入力の誤りにする）。
    None
}

// PNG の規格の優先順（cICP → iCCP → sRGB → gAMA と cHRM）で、最初に見つかったものだけで決める。読めない PNG は、画素を読む側が断るので、ここでは黙る。
fn png_reason(bytes: &[u8]) -> Option<String> {
    // read_info は、見出しから最初の画素の前までのチャンクを読む。? は、Err（.ok() で None にしたもの）ならその場で None を返す。
    // 上限つきの設定を作る。bytes は、png が確保してよい最大のバイト数（iCCP の展開もこの中）。
    let limits = Limits {
        bytes: ICC_MAX_BYTES,
    };
    // new_with_limits は、Decoder::new と同じで、上限を自分で決める版。
    let reader = Decoder::new_with_limits(Cursor::new(bytes), limits)
        .read_info()
        .ok()?;
    // info は、読んだ付属情報。借りて使う。
    let info = reader.info();
    // if let Some(code) = 値 は、値があるときだけ中身を code に取り出して実行する。cICP は、原色と伝達特性の番号（ITU-T H.273）。
    if let Some(code) = info.coding_independent_code_points {
        // 原色 1 は BT.709（sRGB と同じ）、伝達特性 13 は sRGB。&& は「かつ」。
        let srgb = code.color_primaries == 1 && code.transfer_function == 13;
        // (!srgb) は真偽をひっくり返す。bool.then(|| 値) は、true のときだけ Some(値)、false なら None。つまり sRGB でなければ理由を返す。
        return (!srgb).then(|| {
            format!(
                "cICP の原色が {}・伝達特性が {} で、sRGB（原色 1・伝達特性 13）ではありません",
                code.color_primaries, code.transfer_function
            )
        });
    }
    // &info.icc_profile は、Option の中身を借りる。プロファイルがあれば、その判定をそのまま返す。
    if let Some(profile) = &info.icc_profile {
        return icc_reason(profile);
    }
    // sRGB チャンクがあれば、sRGB と書いてあるので黙る。is_some() は、値があるか。
    // iCCP のチャンクがあるのに、プロファイルを読めなかった（壊れている、展開の上限を超えた）ときは、sRGB と確認できない。png は、読めない iCCP を黙って捨てる。
    // png は、読めない iCCP（壊れている・上限を超えた）の誤りを捨てて、プロファイルを None にする。名前だけ自分で探して、あるのに読めなかったら警告にする。
    if has_iccp(bytes) {
        return Some(
            "iCCP のプロファイルを読めません（壊れているか、展開の上限 16MiB を超えています）"
                .to_string(),
        );
    }
    if info.srgb.is_some() {
        return None;
    }
    // match は、値の形で分ける。(a, b) は 2 つの値の組で、gAMA と cHRM を同時に見る。
    match (info.gama_chunk, info.chrm_chunk) {
        // どちらも無ければ、何も書かれていないので黙る。
        (None, None) => None,
        // `形 if 条件 =>` は、形が合って、さらに条件も真のときだけ当てはまる（マッチガード）。そろって sRGB の値なら黙る。
        (Some(gamma), Some(chrm)) if gamma_is_srgb(gamma.into_value()) && chrm_is_srgb(&chrm) => {
            None
        }
        // _ は残り全部（片方だけ・値が違う）。
        _ => Some("gAMA と cHRM が、そろって sRGB の値であるとは確認できません".to_string()),
    }
}

// 画素（IDAT）より前に、iCCP のチャンクがあるか。チャンクは、長さ（4）・名前（4）・中身・CRC（4）の並び。
fn has_iccp(bytes: &[u8]) -> bool {
    // 署名（8 バイト）の後ろから、チャンクを順にたどる。
    let mut rest = bytes.get(PNG_MAGIC.len()..).unwrap_or_default();
    // rest.get(4..8) は、チャンクの名前（4〜8 バイト目）。足りなければ None で、繰り返しが終わる。
    while let Some(name) = rest.get(4..8) {
        // 名前が iCCP なら、あった。b"iCCP" は 4 バイトのバイト列。
        if name == b"iCCP" {
            return true;
        }
        // 先頭の 4 バイトが中身の長さ。usize に入りきらなければ None。
        let length = be32(rest, 0).and_then(|length| usize::try_from(length).ok());
        // let ... else は、形が合わなければ else の中で必ず抜ける。次のチャンクまで飛ばす長さは、中身 + 12（長さ 4・名前 4・CRC 4）。checked_add は、あふれたら None。
        let Some(skip) = length.and_then(|length| length.checked_add(12)) else {
            return false;
        };
        // 画素（IDAT）に着いたら、これより後ろに iCCP は置けない（規格）。探すのをやめる。
        if name == b"IDAT" {
            return false;
        }
        // 次のチャンクへ進む。足りなければ空にして、繰り返しを終える。
        rest = rest.get(skip..).unwrap_or_default();
    }
    false
}

// gAMA が sRGB の値（0.45455）に近いか。
fn gamma_is_srgb(gamma: f32) -> bool {
    near(gamma, SRGB_GAMMA, 0.001)
}

// cHRM の 4 点（白・赤・緑・青）が、どれも sRGB の値に近いか。&png::SourceChromaticities は、png クレートの型を借りる。
fn chrm_is_srgb(chrm: &png::SourceChromaticities) -> bool {
    // 4 点を並びにする。
    let points = [chrm.white, chrm.red, chrm.green, chrm.blue];
    // iter().zip(別の並び) は、2 つの並びを同じ位置どうしの組にする。all(|…| 条件) は、全部の組で条件が真か。|(point, want)| は、組を 2 つの名前にほどくクロージャ。
    // point.0 と point.1 は、組の 1 つ目（x）と 2 つ目（y）。into_value() は、png の固定小数（10 万倍の整数）を f32 にする。
    points.iter().zip(SRGB_CHRM).all(|(point, want)| {
        near(point.0.into_value(), want.0, 0.001) && near(point.1.into_value(), want.1, 0.001)
    })
}

// 2 つの値の差（abs は絶対値）が許す幅（tolerance）以内か。
fn near(value: f32, want: f32, tolerance: f32) -> bool {
    (value - want).abs() <= tolerance
}

// JPEG は ICC（APP2）を優先し、無ければ EXIF の ColorSpace を見る。どちらも無ければ黙る。
fn jpeg_reason(bytes: &[u8]) -> Option<String> {
    // プロファイルがあれば、その判定を返す（EXIF は見ない）。&profile で借りて渡す。
    if let Some(profile) = jpeg_icc_profile(bytes) {
        return icc_reason(&profile);
    }
    // EXIF の ColorSpace（Option<u16>）で分ける。None | Some(EXIF_SRGB) は「無い、または 1」。定数もパターンに書ける。
    match color_space(bytes) {
        None | Some(EXIF_SRGB) => None,
        Some(EXIF_UNCALIBRATED) => Some(
            "EXIF の ColorSpace が未校正（0xFFFF）です。Adobe RGB などの可能性があります"
                .to_string(),
        ),
        // Some(other) は、残りの値を other という名前で受ける。{other} は、format! の中にその値を埋める。
        Some(other) => Some(format!(
            "EXIF の ColorSpace が {other} で、sRGB（1）ではありません"
        )),
    }
}

// APP2 の ICC の区画を、番号の順につないだプロファイル。区画は、印（12 バイト）・何番目・全部でいくつ（各 1 バイト）・断片。SOS か EOI の前までを順にたどる。
fn jpeg_icc_profile(jpeg: &[u8]) -> Option<Vec<u8>> {
    // (番号, 断片) の組を集める入れ物。Vec<(u8, &[u8])> は、組の並び。&[u8] は、元のバイト列を借りた断片。
    let mut parts: Vec<(u8, &[u8])> = Vec::new();
    // 先頭の 2 バイト（SOI の印）を飛ばす。get(2..) は 2 番目から後ろ（足りなければ None）。
    let mut rest = jpeg.get(2..)?;
    // 区画の前の詰め物の 0xFF（FF FF E2 のように続く）を、毎回先に除く（exif.rs の without_padding。除かないと、詰め物の後ろの ICC を見落とす）。
    // while let は、形が合う間だけ繰り返す。[0xFF, marker, high, low, ..] は、先頭が 0xFF で、次に種類・長さの上位と下位のバイトが続き、残りは .. で読み飛ばす形。
    while let [0xFF, marker, high, low, ..] = without_padding(rest) {
        // while let の条件で見たのと同じ並び（詰め物を除いたもの）。以降は rest ではなく marked を読む。
        let marked = without_padding(rest);
        // from_be_bytes は、大きい順に並んだ 2 バイトを 1 つの数にする。usize::from で広げる。長さは、この 2 バイト自身を含む。
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        // SOS（画素の始まり、0xDA）か EOI（終わり、0xD9）に着くか、長さがおかしければ止める。matches! は、値が形に合うか。break は、繰り返しを抜ける。
        if matches!(marker, 0xD9 | 0xDA) || length < 2 {
            break;
        }
        // 区画の中身（印の 4 バイトを除いた分）。unwrap_or_default() は、足りないとき空の並びにする。
        let body = marked.get(4..length + 2).unwrap_or_default();
        // 種類が APP2（0xE2）で、先頭が ICC の印なら、中身を取り出す。*marker の * は、借りた値の中身。
        if *marker == 0xE2 && body.starts_with(ICC_SIGNATURE) {
            let after = body.get(ICC_SIGNATURE.len()..).unwrap_or_default();
            // [index, _total, data @ ..] は、先頭の 2 バイトに名前を付け、残り全部を data として取る形。_ で始まる名前は使わない値。
            if let [index, _total, data @ ..] = after {
                parts.push((*index, data));
            }
        }
        // 次の区画へ進む。
        rest = marked.get(length + 2..).unwrap_or_default();
    }
    // sort_by_key は、キー（組の 1 つ目＝番号）の小さい順に並べ替える。
    parts.sort_by_key(|part| part.0);
    // 1 つもなければ None。あれば、断片を順につないで 1 本の Vec にする（flat_map は、断片ごとのバイトを 1 列にほどく。copied は、借りたバイトを値にする）。
    (!parts.is_empty()).then(|| {
        parts
            .iter()
            .flat_map(|part| part.1.iter().copied())
            .collect()
    })
}

// ICC プロファイルが、RGB で、原色（rXYZ・gXYZ・bXYZ）が sRGB と合うかを見る。伝達特性（曲線）は見ない。原色を持たないプロファイル（LUT 型など）は、確認できないとして警告する。
fn icc_reason(profile: &[u8]) -> Option<String> {
    // 16〜20 バイト目がデータの色空間。"RGB " 以外（GRAY など）は、確認できない。Some(b"RGB ") は、借りた 4 バイトと比べる形。
    if profile.get(16..20) != Some(b"RGB ") {
        return Some("ICC プロファイルの色空間が RGB ではありません".to_string());
    }
    // 3 つの原色の全部（all）が、タグを読めて（is_some_and）、3 つの値がどれも 0.005 以内で sRGB の値と合うこと。
    let matches = SRGB_PRIMARIES.iter().all(|(name, want)| {
        icc_xyz(profile, name)
            .is_some_and(|got| got.iter().zip(want).all(|(a, b)| (a - b).abs() <= 0.005))
    });
    // 合っていなければ理由を返す（(!matches).then(...) は、上の PNG と同じ書き方）。
    (!matches).then(|| {
        "ICC プロファイルの原色が sRGB と一致しません（原色を読めない場合を含みます）".to_string()
    })
}

// タグの表から名前の合うタグを探し、XYZ 型（印 4・予約 4・s15Fixed16 が 3 つ）の 3 つの値を返す。
fn icc_xyz(profile: &[u8], name: &[u8; 4]) -> Option<[f64; 3]> {
    // タグの数（128 バイト目の 4 バイト）。usize::try_from(x).ok()? は、入りきらなければ None で抜ける。
    let count = usize::try_from(be32(profile, ICC_HEADER_LEN)?).ok()?;
    // 0..count は 0 から count 未満の範囲。表の外を読むと get が None になり、? でそこで抜ける（数が大きくても、プロファイルの長さで止まる）。
    for index in 0..count {
        // 1 つ目の項目は、数（4 バイト）の後ろ。1 項目は 12 バイト（名前 4・場所 4・大きさ 4）。
        let entry = ICC_HEADER_LEN + 4 + index * 12;
        // 名前が違えば、次の項目へ。continue は、繰り返しの残りを飛ばして次へ進む。
        if profile.get(entry..entry + 4)? != name {
            continue;
        }
        // タグの中身の場所（項目の 2 つ目の 4 バイト）。XYZ 型は 20 バイト。checked_add は、あふれたら None。
        let at = usize::try_from(be32(profile, entry + 4)?).ok()?;
        let data = profile.get(at..at.checked_add(20)?)?;
        // |offset: usize| ... は、引数に型を書いたクロージャ。大きい順の 4 バイトを i32（符号つき）に直し、65536 で割る（s15Fixed16 は、下 16 ビットが小数）。
        let fixed = |offset: usize| {
            be32(data, offset).map(|raw| f64::from(i32::from_be_bytes(raw.to_be_bytes())) / 65536.0)
        };
        // 先頭 4 バイトが "XYZ " のときだけ、3 つの値を返す。then_some(値) は、true のとき Some(値)（値は先に作られる）。
        return (data.get(..4)? == b"XYZ ").then_some([fixed(8)?, fixed(12)?, fixed(16)?]);
    }
    // 見つからなければ None。
    None
}

// バイト列の at 番目から、大きい順の 4 バイトを u32 にする。足りなければ None。
fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    // try_into() は、4 バイトのスライスを [u8; 4] の配列に変える（長さが違えば Err）。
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
        // vec![0; 128] は、0 を 128 個並べた Vec（見出しの部分）。
        let mut profile = vec![0; 128];
        // profile[16..20] は 16〜20 バイト目のスライス。copy_from_slice は、同じ長さの別のスライスの中身を写す。
        profile[16..20].copy_from_slice(space);
        // map_or(代わりの値, |中身| 式) は、None なら代わりの値、Some なら式の結果。to_vec() は、配列を Vec にする。
        let rows = primaries.map_or(Vec::new(), |rows| rows.to_vec());
        // as u32 は、数の型の変換。to_be_bytes は、数を大きい順のバイトの並びにする。extend は、並びを後ろに足す。
        profile.extend((rows.len() as u32).to_be_bytes());
        // .iter().take(n).enumerate() は、先頭から n 個を、(番号, 値) の組にして順に取り出す。タグの表の項目（名前・場所・大きさ）を足していく。
        for (index, name) in [b"rXYZ", b"gXYZ", b"bXYZ"]
            .iter()
            .take(rows.len())
            .enumerate()
        {
            profile.extend(name.iter());
            profile.extend((128 + 4 + 36 + index as u32 * 20).to_be_bytes());
            profile.extend(20u32.to_be_bytes());
        }
        // XYZ 型のデータ。印 "XYZ " と予約の 4 バイト、そのあとに 3 つの値を s15Fixed16（65536 倍した符号つき整数）で並べる。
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
        // with_info は、付属情報（ICC・gAMA・cHRM）を持った Encoder を作る。&mut out は、書き込み先の Vec を貸す。expect は、失敗したらテストを止める（テストの中だけで使ってよい）。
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
        // CRC-32 を 1 ビットずつ計算する（多項式 0xEDB88320）。chain は、2 つの並びをつなげて 1 つにたどる。^= は「排他的論理和を取って代入」、>> は右へのビットずらし。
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
        // 署名 8 バイト + IHDR（長さ 4・名前 4・中身 13・CRC 4）= 33 バイト目の後ろに差し込む。[a, b, c].concat() は、スライスを並べて 1 つの Vec につなぐ。
        [&png[..33], &chunk, &png[33..]].concat()
    }

    // JPEG の APP2 の ICC の区画の中身（印・何番目・全部で何個・断片）。
    fn icc_segment(index: u8, total: u8, part: &[u8]) -> (u8, Vec<u8>) {
        (0xE2, [b"ICC_PROFILE\0", &[index, total][..], part].concat())
    }

    // EXIF（APP1）。IFD0 は 2 項目（向き、ExifIFD への指し手）、ExifIFD も 2 項目（版、ColorSpace）で、探す項目が先頭でない並びにする。big は、バイト順が MM（大きい順）か。
    fn exif_color_space(value: u16, big: bool) -> (u8, Vec<u8>) {
        let short = |number: u16| {
            if big {
                number.to_be_bytes()
            } else {
                number.to_le_bytes()
            }
        };
        let long = |number: u32| {
            if big {
                number.to_be_bytes()
            } else {
                number.to_le_bytes()
            }
        };
        let mut body = b"Exif\0\0".to_vec();
        body.extend(if big { b"MM" } else { b"II" });
        body.extend(short(42));
        // IFD0 は 8 バイト目から: 項目の数 2、向き（0x0112・SHORT・1・値 1）、ExifIFD への指し手（0x8769・LONG・1・場所 38）、次の IFD なし。
        body.extend(long(8));
        body.extend(short(2));
        for (tag, kind, count, field) in [
            (0x0112, 3, 1, [short(1), [0, 0]].concat()),
            (0x8769, 4, 1, long(38).to_vec()),
        ] {
            body.extend(short(tag));
            body.extend(short(kind));
            body.extend(long(count));
            body.extend(field);
        }
        body.extend(long(0));
        // ExifIFD は 38 バイト目から: 項目の数 2、版（0x9000・UNDEFINED・4・"0230"）、ColorSpace（0xA001・SHORT・1・値）、次の IFD なし。
        body.extend(short(2));
        for (tag, kind, count, field) in [
            (0x9000, 7, 4, b"0230".to_vec()),
            (0xA001, 3, 1, [short(value), [0, 0]].concat()),
        ] {
            body.extend(short(tag));
            body.extend(short(kind));
            body.extend(long(count));
            body.extend(field);
        }
        body.extend(long(0));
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
        // x だけ合って y が違う点、y だけ合って x が違う点も、sRGB の値とは見ない。
        for point in [(0.64, 0.40), (0.70, 0.33)] {
            let mut moved = SRGB_CHRM;
            moved[1] = point;
            assert!(
                non_srgb_reason(&with_gamma_chromaticities(0.45455, Some(moved))).is_some(),
                "{point:?}"
            );
        }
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
    fn png_の_iccp_が展開の上限を超えるほど大きいか壊れていれば_読めないとして警告する() {
        // 0 だけの 20MiB は、圧縮するとごく小さい（展開すると上限の 16MiB を超える）。
        let huge = with_profile(vec![0; 20 << 20]);
        let broken = with_chunk(&png_with(plain_info(), false), b"iCCP", b"x\0\0broken");

        for (label, png) in [("巨大", huge), ("壊れた", broken)] {
            let reason = non_srgb_reason(&png);

            assert!(
                reason.as_ref().is_some_and(|text| text.contains("iCCP")),
                "{label}: {reason:?}"
            );
        }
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
        for big in [false, true] {
            assert_eq!(
                non_srgb_reason(&gray_jpeg(&[exif_color_space(1, big)])),
                None,
                "big={big}"
            );
        }
        let reason = non_srgb_reason(&gray_jpeg(&[exif_color_space(0xFFFF, false)]));
        assert!(
            reason
                .as_ref()
                .is_some_and(|text| text.contains("ColorSpace")),
            "{reason:?}"
        );
        assert!(non_srgb_reason(&gray_jpeg(&[exif_color_space(2, true)])).is_some());
    }

    #[test]
    fn jpeg_の_icc_は_印の合わない_app2_と空の区画を読み飛ばして見つける() {
        // 印の合わない APP2（印の後ろの 0 が、番号 0 の断片に読まれると、つなぐ順で ICC より前に来て、プロファイルを壊す）と、中身が空の区画（長さ 2）。
        let junk = [
            (0xE2, [b"MPF\0".to_vec(), vec![0; 14]].concat()),
            (0xE2, Vec::new()),
        ];
        let with_profile = |profile: &[u8]| {
            let mut segments = junk.to_vec();
            segments.push(icc_segment(1, 1, profile));
            gray_jpeg(&segments)
        };

        assert_eq!(
            non_srgb_reason(&with_profile(&icc(b"RGB ", Some(SRGB)))),
            None
        );
        assert!(non_srgb_reason(&with_profile(&icc(b"RGB ", Some(P3)))).is_some());
    }

    #[test]
    fn jpeg_の区画の前に詰め物の_ff_があっても_icc_を見落とさない() {
        let p3 = icc(b"RGB ", Some(P3));
        let xmp = (0xE1, b"http://ns.adobe.com/xap/1.0/\0<x/>".to_vec());
        for padding in 1..=3 {
            // 先頭の区画の前（SOI の直後）と、2 番目の区画の前（ICC の APP2 の印 FF E2 の位置）に、詰め物の 0xFF を足す。
            let mut first = gray_jpeg(&[icc_segment(1, 1, &p3)]);
            let mut second = gray_jpeg(&[xmp.clone(), icc_segment(1, 1, &p3)]);
            let at = second
                .windows(2)
                .position(|pair| pair == [0xFF, 0xE2])
                .expect("APP2 がある");
            for _ in 0..padding {
                first.insert(2, 0xFF);
                second.insert(at, 0xFF);
            }

            assert!(non_srgb_reason(&first).is_some(), "先頭 {padding} 個");
            assert!(non_srgb_reason(&second).is_some(), "途中 {padding} 個");
        }
    }

    #[test]
    fn jpeg_は_icc_があれば_exif_の_colorspace_より_icc_を優先する() {
        let srgb = icc(b"RGB ", Some(SRGB));
        let segments = [icc_segment(1, 1, &srgb), exif_color_space(0xFFFF, false)];

        assert_eq!(non_srgb_reason(&gray_jpeg(&segments)), None);
    }

    #[test]
    fn png_でも_jpeg_でもない中身と壊れた_png_は黙る() {
        assert_eq!(non_srgb_reason(b"GIF89a"), None);
        assert_eq!(non_srgb_reason(b""), None);
        assert_eq!(non_srgb_reason(b"\x89PNG\r\n\x1a\nxxxx"), None);
    }
}
