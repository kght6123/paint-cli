// 道ごとの返事。Host とメソッドの検査は、ここに来る前に guard が済ませている。
use crate::http::{Request, Response};

// 画面の代わりの 1 ページ（web/ のビルドを埋め込むのは別の変更）。外のサイトは何も読み込まない。
const INDEX_HTML: &str = "<!doctype html>\n<html lang=\"ja\">\n<head>\n<meta charset=\"utf-8\">\n<title>paint serve</title>\n</head>\n<body>\n<p>paint serve は動いています（閲覧専用）。</p>\n</body>\n</html>\n";

/// 道に合う返事を作る。知らない道は 404（JSON）。
#[must_use]
pub fn route(request: &Request) -> Response {
    match request.path.as_str() {
        "/" | "/index.html" => Response::html(INDEX_HTML),
        _ => Response::error(404, "not_found", "その道はありません"),
    }
}

#[cfg(test)]
mod tests {
    use super::route;
    use crate::http::Request;

    fn get(path: &str) -> Request {
        Request {
            hosts: vec!["127.0.0.1:1".to_string()],
            method: "GET".to_string(),
            path: path.to_string(),
            query: String::new(),
        }
    }

    #[test]
    fn ルートは_html_を返し_外のサイトを読み込まない() {
        for path in ["/", "/index.html"] {
            let response = route(&get(path));
            let text = String::from_utf8_lossy(&response.body).into_owned();

            assert_eq!(response.status, 200);
            assert!(response.content_type.starts_with("text/html"));
            assert!(!text.contains("http://") && !text.contains("https://"));
        }
    }

    #[test]
    fn 知らない道は_404_の_json() {
        let response = route(&get("/nothing"));
        let value: serde_json::Value = serde_json::from_slice(&response.body).expect("本文は JSON");

        assert_eq!(response.status, 404);
        assert_eq!(value["error"]["kind"], "not_found");
    }
}
