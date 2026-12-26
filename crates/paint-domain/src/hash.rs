#[must_use]
pub fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::blake3_hex;

    #[test]
    fn 空の入力のハッシュは公開されている値と一致する() {
        let hex = blake3_hex(&[]);

        assert_eq!(
            hex,
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
        );
    }

    #[test]
    fn 入力が1バイト違えばハッシュも変わる() {
        let a = blake3_hex(&[1, 2, 3]);
        let b = blake3_hex(&[1, 2, 4]);

        assert_ne!(a, b);
        assert_eq!(a.len(), 64);
    }
}
