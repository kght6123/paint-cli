// sRGB と確認できない入力画像への警告（DESIGN §4）。調べるのは paint-infra、ここは標準エラーへの出し方だけを決める。
// use は、ほかの名前を使えるようにする。non_srgb_reason は paint-infra の関数（確認できない理由を返す）、json! は JSON を書いたとおりに作るマクロ。
use paint_infra::color_space::non_srgb_reason;
use serde_json::json;

/// 入力のバイト列が sRGB と確認できなければ、警告を標準エラーに JSON 1 行で出す。終了コードも標準出力も変えない。
pub fn warn_if_not_srgb(bytes: &[u8]) {
    // if let Some(x) = 値 は、値があるときだけ中身を取り出して実行する。eprintln! は標準エラーに 1 行出す（println! の標準出力でないほう）。{} に、後ろの値が入る。
    if let Some(reason) = non_srgb_reason(bytes) {
        eprintln!("{}", warning_json(&reason));
    }
}

// 警告の 1 行。エラーの JSON（{"error": ...}）と並べた形で、{"warning": {"kind", "message"}}。
fn warning_json(reason: &str) -> String {
    // json!({ ... }) は、JSON を書いたとおりに作る。format! は文字列を組み立てるマクロで、{reason} に変数 reason が入る。.to_string() で 1 行の文字にする（引用符や改行は自動で逃がす）。
    json!({
        "warning": {
            "kind": "non_srgb",
            "message": format!(
                "入力画像は sRGB と確認できません（{reason}）。色は変換せず、画素の値をそのまま sRGB として扱います"
            ),
        }
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    // use super::... は、すぐ上のモジュール（このファイル）の名前を使う。
    use super::warning_json;
    use serde_json::Value;

    #[test]
    fn 警告は_warning_の下に種類と理由つきの文を持つ_1行の_json() {
        let line = warning_json("ICC の原色が違う");

        assert!(!line.contains('\n'));
        let value: Value = serde_json::from_str(&line).expect("JSON");
        assert_eq!(value["warning"]["kind"], "non_srgb");
        let message = value["warning"]["message"].as_str().expect("文");
        assert!(message.contains("ICC の原色が違う") && message.contains("変換せず"));
    }
}
