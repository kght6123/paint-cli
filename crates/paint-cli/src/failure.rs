// :: の説明は crates/paint-usecase/src/error.rs。ここでは paint_usecase の error モジュールの Error を使う。
use paint_usecase::apply::ApplyError;
use paint_usecase::error::Error;
// json は JSON を組み立てるマクロ。
use serde_json::json;

// 失敗を2つに分ける。Usage は引数のまちがい（clap が見つける）、Usecase は paint-usecase のエラー。
// 終了コードへの対応は、ここ（paint-cli）にだけ置く。
pub enum Failure {
    // AtLine は、ファイルの何行目かが分かるエラー（apply）。(usize, Error) は、名前なしの 2 つの値。
    AtLine(usize, Error),
    Usage(String),
    // cfg_attr(条件, 属性) は、条件が合うときだけ属性を付ける。ここは「テストでないときだけ」。
    // expect(dead_code, reason) は、「使われていない」警告が出るはずだと宣言する。出なくなったらエラーになるので、消し忘れに気づける。
    // （#[allow] は禁止。理由つきの expect だけ使う）
    // Usecase は、paint-usecase から来たエラー。init などのコマンドを足したので、使われていないという警告の expect は外した。
    Usecase(Error),
}

// Failure にメソッドを足す。
impl Failure {
    #[must_use]
    // u8 は 0〜255 の整数。終了コードの型。
    pub fn exit_code(&self) -> u8 {
        match self {
            // _ は「中身は使わない」。=> の右が、その形のときの値。引数エラーは 2（clap 既定と同じ）。
            Self::Usage(_) => 2,
            // Usecase の中のエラーは、下の別の関数で終了コードに変える。match を1段ずつに分けると、_ => で逃げても clippy が止める。
            Self::AtLine(_, error) | Self::Usecase(error) => usecase_exit_code(error),
        }
    }

    #[must_use]
    // 'static は、プログラムの最後まで生きる借り物のこと。"..." と直接書いた文字列がそれ。
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Usage(_) => "usage",
            Self::AtLine(_, error) | Self::Usecase(error) => usecase_kind(error),
        }
    }

    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::Usage(message) => message,
            Self::AtLine(_, error) | Self::Usecase(error) => error.message(),
        }
    }

    #[must_use]
    // String は持ち主のある文字列。
    pub fn to_json(&self) -> String {
        // json!({ ... }) は JSON を作る。.to_string() で1行の文字にする。引用符や改行は自動で逃がしてくれる。
        let mut error = json!({
            "code": self.exit_code(),
            "kind": self.kind(),
            "message": self.message(),
        });
        // 行があるときだけ、項目 line を足して、メッセージの先頭にも行番号を付ける。
        if let Self::AtLine(line, _) = self {
            error["line"] = json!(line);
            error["message"] = json!(format!("{line} 行目: {}", self.message()));
        }

        json!({ "error": error }).to_string()
    }
}

// From は、型を変える約束（error.rs で説明済み）。これで、paint-usecase の Error を ? でそのまま Failure にできる。
impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Usecase(error)
    }
}

// usecase の apply のエラーは、行の有無で形を選ぶ。
impl From<ApplyError> for Failure {
    fn from(failed: ApplyError) -> Self {
        match failed.line {
            Some(line) => Self::AtLine(line, failed.error),
            None => Self::Usecase(failed.error),
        }
    }
}

// 設計書の終了コード: 1 内部エラー、2 引数エラー、3 対象なし、4 競合、5 入力ハッシュ不一致。
fn usecase_exit_code(error: &Error) -> u8 {
    match error {
        Error::Internal(_) => 1,
        Error::InvalidInput(_) => 2,
        Error::NotFound(_) => 3,
        Error::Conflict(_) => 4,
        Error::HashMismatch(_) => 5,
    }
}

fn usecase_kind(error: &Error) -> &'static str {
    match error {
        Error::Internal(_) => "internal",
        Error::InvalidInput(_) => "invalid_input",
        Error::NotFound(_) => "not_found",
        Error::Conflict(_) => "conflict",
        Error::HashMismatch(_) => "hash_mismatch",
    }
}

#[cfg(test)]
mod tests {
    // use super::名前 は、1つ上のモジュール（このファイルの本体）の名前を使う。
    // 初出は crates/paint-usecase/src/error.rs のテスト（use super::Error;）。
    use super::Failure;
    use paint_usecase::error::Error;
    // Value は、中身が何でも入る JSON の値の型。
    use serde_json::Value;

    // テスト用の小さな関数。テストの中でも関数は書ける。
    fn usecase(error: Error) -> Failure {
        Failure::Usecase(error)
    }

    #[test]
    fn エラーの種類ごとに決めた終了コードになる() {
        // (a, b) はタプル（違う型をまとめた組）。表のように並べて、1つのテストで全部確かめる。
        let table = [
            (usecase(Error::Internal(String::new())), 1),
            (usecase(Error::InvalidInput(String::new())), 2),
            (Failure::Usage(String::new()), 2),
            (usecase(Error::NotFound(String::new())), 3),
            (usecase(Error::Conflict(String::new())), 4),
            (usecase(Error::HashMismatch(String::new())), 5),
        ];

        // for は繰り返し。(failure, expected) で、組を2つの変数に分けて取り出す。
        for (failure, expected) in table {
            // assert_eq! の3つ目以降は、落ちたときに出す説明。
            assert_eq!(failure.exit_code(), expected, "{}", failure.kind());
        }
    }

    #[test]
    fn エラーの種類ごとに決めた名前になる() {
        let table = [
            (usecase(Error::Internal(String::new())), "internal"),
            (usecase(Error::InvalidInput(String::new())), "invalid_input"),
            (Failure::Usage(String::new()), "usage"),
            (usecase(Error::NotFound(String::new())), "not_found"),
            (usecase(Error::Conflict(String::new())), "conflict"),
            (usecase(Error::HashMismatch(String::new())), "hash_mismatch"),
        ];

        for (failure, expected) in table {
            assert_eq!(failure.kind(), expected);
        }
    }

    #[test]
    fn エラーの出力は_error_の下にコードと種類とメッセージを持つ() {
        let failure = usecase(Error::NotFound("blob がありません".to_string()));

        // from_str は文字から JSON を読む。結果は Result で、.expect("...") は、失敗ならこの説明を出してテストを落とす。
        // （テストの中だけ unwrap や expect を使ってよい）
        let value: Value = serde_json::from_str(&failure.to_json()).expect("JSON として読める");

        assert_eq!(
            value,
            serde_json::json!({
                "error": { "code": 3, "kind": "not_found", "message": "blob がありません" }
            })
        );
    }

    #[test]
    fn 行のあるエラーは行番号を_line_とメッセージの両方に入れる() {
        let failure = Failure::AtLine(3, Error::NotFound("範囲 r9 がありません".to_string()));

        let value: Value = serde_json::from_str(&failure.to_json()).expect("JSON として読める");

        assert_eq!(
            value,
            serde_json::json!({
                "error": {
                    "code": 3,
                    "kind": "not_found",
                    "message": "3 行目: 範囲 r9 がありません",
                    "line": 3
                }
            })
        );
    }

    #[test]
    fn エラーの出力は1行で引用符や改行を壊さない() {
        let failure = Failure::Usage("a \"b\"\nc".to_string());

        let json = failure.to_json();
        let value: Value = serde_json::from_str(&json).expect("JSON として読める");

        // assert! は式が true か確かめる。! は「でない」。'\n' は1文字（改行）。
        assert!(!json.contains('\n'));
        assert_eq!(value["error"]["message"], "a \"b\"\nc");
    }
}
