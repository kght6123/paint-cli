use paint_usecase::error::Error;
use serde_json::json;

pub enum Failure {
    Usage(String),
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "コマンドを作るブランチから使う。使い始めたらこの expect を消す"
        )
    )]
    Usecase(Error),
}

impl Failure {
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::Usecase(error) => usecase_exit_code(error),
        }
    }

    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Usage(_) => "usage",
            Self::Usecase(error) => usecase_kind(error),
        }
    }

    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::Usage(message) => message,
            Self::Usecase(error) => error.message(),
        }
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        json!({
            "error": {
                "code": self.exit_code(),
                "kind": self.kind(),
                "message": self.message(),
            }
        })
        .to_string()
    }
}

fn usecase_exit_code(error: &Error) -> u8 {
    match error {
        Error::Internal(_) => 1,
        Error::NotFound(_) => 3,
        Error::Conflict(_) => 4,
        Error::HashMismatch(_) => 5,
    }
}

fn usecase_kind(error: &Error) -> &'static str {
    match error {
        Error::Internal(_) => "internal",
        Error::NotFound(_) => "not_found",
        Error::Conflict(_) => "conflict",
        Error::HashMismatch(_) => "hash_mismatch",
    }
}

#[cfg(test)]
mod tests {
    use super::Failure;
    use paint_usecase::error::Error;
    use serde_json::Value;

    fn usecase(error: Error) -> Failure {
        Failure::Usecase(error)
    }

    #[test]
    fn エラーの種類ごとに決めた終了コードになる() {
        let table = [
            (usecase(Error::Internal(String::new())), 1),
            (Failure::Usage(String::new()), 2),
            (usecase(Error::NotFound(String::new())), 3),
            (usecase(Error::Conflict(String::new())), 4),
            (usecase(Error::HashMismatch(String::new())), 5),
        ];

        for (failure, expected) in table {
            assert_eq!(failure.exit_code(), expected, "{}", failure.kind());
        }
    }

    #[test]
    fn エラーの種類ごとに決めた名前になる() {
        let table = [
            (usecase(Error::Internal(String::new())), "internal"),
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

        let value: Value = serde_json::from_str(&failure.to_json()).expect("JSON として読める");

        assert_eq!(
            value,
            serde_json::json!({
                "error": { "code": 3, "kind": "not_found", "message": "blob がありません" }
            })
        );
    }

    #[test]
    fn エラーの出力は1行で引用符や改行を壊さない() {
        let failure = Failure::Usage("a \"b\"\nc".to_string());

        let json = failure.to_json();
        let value: Value = serde_json::from_str(&json).expect("JSON として読める");

        assert!(!json.contains('\n'));
        assert_eq!(value["error"]["message"], "a \"b\"\nc");
    }
}
