// must_use は、戻り値を捨てると警告を出す指示（error.rs で説明済み）。
#[must_use]
// &[u8] は、バイト（0〜255 の数）の並びを借りたもの（スライス）。u8 は 8 ビットの符号なしの整数。
// String は持ち主のある文字列。BLAKE3 は、入力が1バイトでも違えば全く違う値になるハッシュの方式。
pub fn blake3_hex(bytes: &[u8]) -> String {
    // blake3::hash は外のクレート blake3 の関数。to_hex() で 16 進（0-9 a-f）の文字にし、to_string() で String にする。
    // 32 バイトのハッシュが、64 文字の 16 進になる。blob（画素のファイル）の名前に使う。
    blake3::hash(bytes).to_hex().to_string()
}

#[cfg(test)]
mod tests {
    // 上のファイルの関数 blake3_hex を、このテストで使う。
    use super::blake3_hex;

    #[test]
    // &[] は空のスライス。空の入力の BLAKE3 は、仕様で決まった値（公開されている）。
    fn 空の入力のハッシュは公開されている値と一致する() {
        let hex = blake3_hex(&[]);

        assert_eq!(
            hex,
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
        );
    }

    #[test]
    fn 入力が1バイト違えばハッシュも変わる() {
        // &[1, 2, 3] は、3つの数の並びを借りたもの。assert_ne! は2つの値が違うことを確かめる。
        let a = blake3_hex(&[1, 2, 3]);
        let b = blake3_hex(&[1, 2, 4]);

        assert_ne!(a, b);
        assert_eq!(a.len(), 64);
    }
}
