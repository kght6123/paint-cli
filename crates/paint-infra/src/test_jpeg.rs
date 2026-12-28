// このファイル全体がテストのときだけ組み込まれる（PR の行数の検査も、テストとして数える）。
// #![...] は、次の項目ではなく、このファイル全体に付ける属性（内側の属性）。cfg(test) は、テストのときだけ組み込む。
#![cfg(test)]

// テスト用の JPEG を、バイト列から組み立てる（実在の絵は使わない）。8×8 の区画（ブロック）ごとに 1 色だけ（DC 成分だけ）を持つ、最小のベースライン JPEG。
// 量子化の表はすべて 1、1 画素あたり 1 色成分につき 1 つの値。ブロックの値 v は、復号すると全画素が v になる。

// 標準の輝度の DC 用ハフマン表（JPEG の規格の表 K.3）。長さごとの符号の数と、符号に当てる値（カテゴリ 0〜11）。
// [u8; 16] は、u8 が 16 個の配列。長さごとの符号の数を並べる。
const DC_COUNTS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];

// ビットを並べて、バイトにする。0xFF のあとには 0x00 を足す（JPEG の決まり）。最後は 1 で埋める。
// Default は、既定の値（数は 0、Vec は空）で Bits::default() と作れるようにする。
#[derive(Default)]
// ビットを 1 つずつ足して、バイトにしていく入れ物。
struct Bits {
    bytes: Vec<u8>,
    filled: u32,
    pending: u32,
}

impl Bits {
    // mut self は、自分を受け取って（持ち主が移る）、中身を変えられる形にする。使い終わるので、そのあと bytes を返せる。
    fn finish(mut self) -> Vec<u8> {
        // while は、条件が true の間繰り返す。8 ビットにそろうまで 1 を足す。
        while self.filled != 0 {
            self.put(1, 1);
        }
        self.bytes
    }

    // &mut self は、自分を書き換える借り方。
    fn put(&mut self, value: u32, length: u32) {
        // .rev() は、範囲を逆の順にする。上位のビットから足す。
        for shift in (0..length).rev() {
            // >> は右へのビットずらし、& 1 は最下位の 1 ビットだけ残す。
            self.push_bit((value >> shift) & 1);
        }
    }

    // 1 ビット足す。8 ビットたまったらバイトにして、0xFF のあとには 0x00 を足す。
    // << は左へのビットずらし、| はビットごとの「または」。
    fn push_bit(&mut self, bit: u32) {
        let pending = self.pending << 1 | bit;
        let done = self.filled == 7;
        // u8::try_from は、入りきるときだけ Ok。expect("...") は、Err なら止まる（テストの中だけで使ってよい）。
        let byte = u8::try_from(pending & 0xFF).expect("8 ビット");
        // if 式で、次の値を選ぶ。
        self.pending = if done { 0 } else { pending };
        self.filled = if done { 0 } else { self.filled + 1 };
        if done {
            self.bytes.push(byte);
            // JPEG の決まり。データの中の 0xFF は、あとに 0x00 を足して、区画の印と区別する。
            if byte == 0xFF {
                self.bytes.push(0);
            }
        }
    }
}

// カテゴリ（0〜11）ごとの DC 用の符号（値, 長さ）。短い符号から順に数えて割り当てる（正準ハフマン）。
// Vec<(u32, u32)> は、(符号の値, 長さ) の組を並べた配列。
fn dc_codes() -> Vec<(u32, u32)> {
    let mut codes = Vec::new();
    let mut code = 0;
    // .iter() は借りて 1 つずつ取り出す。.enumerate() は (番号, 値) の組にする。
    for (index, count) in DC_COUNTS.iter().enumerate() {
        // _ は、値を使わない印。*count は借りた値の中身。
        for _ in 0..*count {
            // push は後ろに足す。外側の ( ) は push の引数、内側の ( ) は組。
            codes.push((code, u32::try_from(index).expect("16 以下") + 1));
            code += 1;
        }
        // <<= は、左へずらして代入する（長さが 1 増えるごとに符号を 1 ビット伸ばす）。
        code <<= 1;
    }
    codes
}

// 区画の幅と高さ（ブロックの数）と、成分ごとの値（ブロックを左上から右へ、次の行へ並べたもの）から、JPEG を作る。
// before_frame は、SOI の直後に入れる区画（APP1 の EXIF や APP14 の Adobe）。(マーカーの 2 バイト目, 中身) の並び。
// pub は外から使える印。(u16, u16) は組の型。&[Vec<u8>] は、Vec<u8> を並べたものを借りた型。
pub fn jpeg(blocks: (u16, u16), planes: &[Vec<u8>], before_frame: &[(u8, Vec<u8>)]) -> Vec<u8> {
    // .len() は要素の数。
    let count = u8::try_from(planes.len()).expect("成分は 4 つまで");
    // .iter() で借りて、.flat_map(|(a, b)| ...) で 1 つの要素から複数のバイトを作って 1 列につなぎ、.collect() で Vec にする。|(marker, body)| は組を分けて名前を付けるクロージャ。
    let extras: Vec<u8> = before_frame
        .iter()
        .flat_map(|(marker, body)| segment(*marker, body))
        .collect();
    // 量子化の表 0（すべて 1）。
    // [&[0][..], &[1; 64]].concat() は、スライスを並べて 1 つの Vec につなぐ。[1; 64] は、1 を 64 個並べた配列。[..] は全体のスライス。
    let quant = segment(0xDB, &[&[0][..], &[1; 64]].concat());
    // フレームの見出し（8 ビット、高さ、幅、成分の数、成分ごとに 番号・標本の比 1×1・量子化の表 0）。
    // (1..=count) は count を含む範囲。|id| [id, 0x11, 0] は、番号ごとに 3 バイトを作る。
    let components: Vec<u8> = (1..=count).flat_map(|id| [id, 0x11, 0]).collect();
    // &(x).to_be_bytes() は、数を大きい順のバイト（配列）にして借りる。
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
    // (0..12).collect::<Vec<u8>>() は、0 から 11 の並び。::<Vec<u8>> は、collect の結果の型を指定する書き方。
    let dc = segment(
        0xC4,
        &[&[0x00][..], &DC_COUNTS, &(0..12).collect::<Vec<u8>>()].concat(),
    );
    // AC の表は、長さ 1 の符号が 1 つだけ（値 0 = ブロックの終わり）。
    let ac = segment(0xC4, &[&[0x10, 1][..], &[0; 15], &[0]].concat());
    // スキャンの見出し（成分ごとに 番号・DC と AC の表 0）。
    let tables: Vec<u8> = (1..=count).flat_map(|id| [id, 0x00]).collect();
    let scan = segment(0xDA, &[&[count][..], &tables, &[0, 63, 0]].concat());

    [
        // [a, b, c].concat() で、Vec を順に 1 つにつなぐ。最後の式なので、これが戻り値。SOI（始まり）から EOI（終わり）まで。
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
// 区画（マーカー・長さ・中身）を作る。
fn segment(marker: u8, body: &[u8]) -> Vec<u8> {
    let length = u16::try_from(body.len()).expect("小さい") + 2;
    // &[0xFF, marker][..] は、2 バイトの配列を借りてスライスにする。.concat() で 3 つをつなぐ。
    [&[0xFF, marker][..], &length.to_be_bytes(), body].concat()
}

// ブロックごと・成分ごとに、DC の差（前のブロックとの差）の符号と、ブロックの終わりを書く。
// 画素の本体（エントロピー符号化したバイト列）を作る。
fn entropy(blocks: (u16, u16), planes: &[Vec<u8>]) -> Vec<u8> {
    let codes = dc_codes();
    let mut bits = Bits::default();
    // vec![値; n] は、同じ値を n 個並べた Vec。0i32 は、型を i32（符号つき 32 ビット）に指定した 0。成分ごとに、前のブロックの DC の値を覚える。
    let mut before = vec![0i32; planes.len()];
    // ブロックを左上から右へ、次の行へ順に回る。
    for index in 0..usize::from(blocks.0) * usize::from(blocks.1) {
        // .zip で 2 つの並びを組にする。.iter_mut() は、書き換える形で借りる。last は書き換えられる借り（&mut i32）。
        for (plane, last) in planes.iter().zip(before.iter_mut()) {
            // DC の値は、(値 - 128) × 8（量子化が 1 のとき、復号の平均が値に戻る）。
            let dc = (i32::from(plane[index]) - 128) * 8;
            let diff = dc - *last;
            // .leading_zeros() は、上位の 0 の数。32 から引くと、値の大きさを表すビット数（カテゴリ）になる。unsigned_abs は符号なしの絶対値。
            let category = 32 - diff.unsigned_abs().leading_zeros();
            // codes[n] は n 番目の要素。組を 2 つの変数に分ける。
            let (code, length) = codes[category as usize];
            // 負の差は、1 を引いた値の下位ビット。
            // JPEG の決まりで、負の値は 1 を引いた値の下位ビットで書く。
            let low = if diff < 0 { diff - 1 } else { diff };
            // *last = は、借りている先の値を書き換える。
            *last = dc;
            // DC のカテゴリの符号を書く。
            bits.put(code, length);
            // .cast_unsigned() は、符号つきの数を、同じビットのまま符号なしとして読み替える。(1 << category) - 1 は、下位 category ビットが 1 のマスク。
            bits.put(low.cast_unsigned() & ((1 << category) - 1), category);
            // AC は、すぐ「ブロックの終わり」（符号 0、1 ビット）。
            bits.put(0, 1);
        }
    }
    bits.finish()
}

// EXIF の区画（APP1）の中身。値が order の向き（1〜8）で、IFD0 に Orientation だけを持つ。big は、バイト順が MM（大きい順）か。
// テスト用の EXIF の区画の中身。big が true なら MM（大きい順）、false なら II（小さい順）。
pub fn exif_body(orientation: u16, big: bool) -> Vec<u8> {
    // |引数| 式 はクロージャ。if big {...} else {...} で、バイト順を選ぶ。変数 big を外から借りて使う。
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
    // .to_vec() は、借りたバイト列から Vec を作る（複製）。
    let mut body = b"Exif\0\0".to_vec();
    // .extend は、並びの全部を後ろに足す。if 式の値（b"MM" か b"II"）をそのまま渡している。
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
