use std::fmt;

#[derive(Debug, Eq, PartialEq)]
pub enum Error {
    Conflict(String),
    HashMismatch(String),
    Internal(String),
    NotFound(String),
}

impl Error {
    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::Conflict(message)
            | Self::HashMismatch(message)
            | Self::Internal(message)
            | Self::NotFound(message) => message,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn 表示はメッセージだけになる() {
        let error = Error::NotFound("blob がありません".to_string());

        assert_eq!(error.to_string(), "blob がありません");
    }

    #[test]
    fn どの種類でもメッセージを取り出せる() {
        let errors = [
            Error::Conflict("a".to_string()),
            Error::HashMismatch("b".to_string()),
            Error::Internal("c".to_string()),
            Error::NotFound("d".to_string()),
        ];

        let messages: Vec<&str> = errors.iter().map(Error::message).collect();

        assert_eq!(messages, ["a", "b", "c", "d"]);
    }
}
