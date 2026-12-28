// このファイル全体がテストのときだけ組み込まれる（PR の行数の検査も、テストとして数える）。
#![cfg(test)]

// テスト用の JPEG を、バイト列から組み立てる（実在の絵は使わない）。8×8 の区画（ブロック）ごとに 1 色だけ（DC 成分だけ）を持つ、最小のベースライン JPEG。
// 量子化の表はすべて 1、1 画素あたり 1 色成分につき 1 つの値。ブロックの値 v は、復号すると全画素が v になる。

// 標準の輝度の DC 用ハフマン表（JPEG の規格の表 K.3）。長さごとの符号の数と、符号に当てる値（カテゴリ 0〜11）。
const DC_COUNTS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];

// ビットを並べて、バイトにする。0xFF のあとには 0x00 を足す（JPEG の決まり）。最後は 1 で埋める。
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    filled: u32,
    pending: u32,
}

impl Bits {
    fn finish(mut self) -> Vec<u8> {
        while self.filled != 0 {
            self.put(1, 1);
        }
        self.bytes
    }

    fn put(&mut self, value: u32, length: u32) {
        for shift in (0..length).rev() {
            self.push_bit((value >> shift) & 1);
        }
    }

    // 1 ビット足す。8 ビットたまったらバイトにして、0xFF のあとには 0x00 を足す。
    fn push_bit(&mut self, bit: u32) {
        let pending = self.pending << 1 | bit;
        let done = self.filled == 7;
        let byte = u8::try_from(pending & 0xFF).expect("8 ビット");
        self.pending = if done { 0 } else { pending };
        self.filled = if done { 0 } else { self.filled + 1 };
        if done {
            self.bytes.push(byte);
            if byte == 0xFF {
                self.bytes.push(0);
            }
        }
    }
}

// カテゴリ（0〜11）ごとの DC 用の符号（値, 長さ）。短い符号から順に数えて割り当てる（正準ハフマン）。
fn dc_codes() -> Vec<(u32, u32)> {
    let mut codes = Vec::new();
    let mut code = 0;
    for (index, count) in DC_COUNTS.iter().enumerate() {
        for _ in 0..*count {
            codes.push((code, u32::try_from(index).expect("16 以下") + 1));
            code += 1;
        }
        code <<= 1;
    }
    codes
}

// 区画の幅と高さ（ブロックの数）と、成分ごとの値（ブロックを左上から右へ、次の行へ並べたもの）から、JPEG を作る。
// before_frame は、SOI の直後に入れる区画（APP1 の EXIF や APP14 の Adobe）。(マーカーの 2 バイト目, 中身) の並び。
pub fn jpeg(blocks: (u16, u16), planes: &[Vec<u8>], before_frame: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let count = u8::try_from(planes.len()).expect("成分は 4 つまで");
    let extras: Vec<u8> = before_frame
        .iter()
        .flat_map(|(marker, body)| segment(*marker, body))
        .collect();
    // 量子化の表 0（すべて 1）。
    let quant = segment(0xDB, &[&[0][..], &[1; 64]].concat());
    // フレームの見出し（8 ビット、高さ、幅、成分の数、成分ごとに 番号・標本の比 1×1・量子化の表 0）。
    let components: Vec<u8> = (1..=count).flat_map(|id| [id, 0x11, 0]).collect();
    let frame = segment(
        0xC0,
        &[
            &[8][..],
            &(blocks.1 * 8).to_be_bytes(),
            &(blocks.0 * 8).to_be_bytes(),
            &[count],
            &components,
        ]
        .concat(),
    );
    // ハフマンの表。DC は標準の表、AC は「ブロックの終わり」の 1 ビット（0）だけ。
    let dc = segment(
        0xC4,
        &[&[0x00][..], &DC_COUNTS, &(0..12).collect::<Vec<u8>>()].concat(),
    );
    let ac = segment(0xC4, &[&[0x10, 1][..], &[0; 15], &[0]].concat());
    // スキャンの見出し（成分ごとに 番号・DC と AC の表 0）。
    let tables: Vec<u8> = (1..=count).flat_map(|id| [id, 0x00]).collect();
    let scan = segment(0xDA, &[&[count][..], &tables, &[0, 63, 0]].concat());

    [
        vec![0xFF, 0xD8],
        extras,
        quant,
        frame,
        dc,
        ac,
        scan,
        entropy(blocks, planes),
        vec![0xFF, 0xD9],
    ]
    .concat()
}

// 区画を作る。長さは、長さの 2 バイト自身を含む。
fn segment(marker: u8, body: &[u8]) -> Vec<u8> {
    let length = u16::try_from(body.len()).expect("小さい") + 2;
    [&[0xFF, marker][..], &length.to_be_bytes(), body].concat()
}

// ブロックごと・成分ごとに、DC の差（前のブロックとの差）の符号と、ブロックの終わりを書く。
fn entropy(blocks: (u16, u16), planes: &[Vec<u8>]) -> Vec<u8> {
    let codes = dc_codes();
    let mut bits = Bits::default();
    let mut before = vec![0i32; planes.len()];
    for index in 0..usize::from(blocks.0) * usize::from(blocks.1) {
        for (plane, last) in planes.iter().zip(before.iter_mut()) {
            // DC の値は、(値 - 128) × 8（量子化が 1 のとき、復号の平均が値に戻る）。
            let dc = (i32::from(plane[index]) - 128) * 8;
            let diff = dc - *last;
            let category = 32 - diff.unsigned_abs().leading_zeros();
            let (code, length) = codes[category as usize];
            // 負の差は、1 を引いた値の下位ビット。
            let low = if diff < 0 { diff - 1 } else { diff };
            *last = dc;
            bits.put(code, length);
            bits.put(low.cast_unsigned() & ((1 << category) - 1), category);
            // AC は、すぐ「ブロックの終わり」（符号 0、1 ビット）。
            bits.put(0, 1);
        }
    }
    bits.finish()
}

// EXIF の区画（APP1）の中身。値が order の向き（1〜8）で、IFD0 に Orientation だけを持つ。big は、バイト順が MM（大きい順）か。
pub fn exif_body(orientation: u16, big: bool) -> Vec<u8> {
    let short = |value: u16| {
        if big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };
    let long = |value: u32| {
        if big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };
    let mut body = b"Exif\0\0".to_vec();
    body.extend(if big { b"MM" } else { b"II" });
    body.extend(short(42));
    body.extend(long(8));
    body.extend(short(1));
    body.extend(short(0x0112));
    body.extend(short(3));
    body.extend(long(1));
    body.extend(short(orientation));
    body.extend([0, 0]);
    body.extend(long(0));
    body
}
