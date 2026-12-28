// 道ごとの返事。Host とメソッドの検査は、ここに来る前に guard が済ませている。
use crate::api::handle;
use crate::http::{Request, Response};
use crate::server::Handler;
use paint_usecase::codec::ImageCodec;
use paint_usecase::error::Error;
use paint_usecase::store::ProjectReader;
use std::sync::Arc;

// 画面の代わりの 1 ページ（web/ のビルドを埋め込むのは別の変更）。外のサイトは何も読み込まない。
// const は定数。\n は改行、\" は文字列の中の引用符。HTML は、外のサイト（CDN）を何も読み込まない。
const INDEX_HTML: &str = "<!doctype html>\n<html lang=\"ja\">\n<head>\n<meta charset=\"utf-8\">\n<title>paint serve</title>\n</head>\n<body>\n<p>paint serve は動いています（閲覧専用）。</p>\n</body>\n</html>\n";

/// 道に合う返事を作る関数を組み立てる。open は、リクエストのたびに保存を（読むだけで）開く関数、codec は PNG の読み書き。どちらも paint-cli が渡す（paint-web は paint-infra を知らない）。
pub fn handler<R, O, C>(open: O, codec: C) -> Handler
where
    R: ProjectReader,
    O: Fn() -> Result<R, Error> + Send + Sync + 'static,
    C: ImageCodec + Send + Sync + 'static,
{
    Arc::new(move |request: &Request| route(request, &open, &codec))
}

/// 道に合う返事を作る。/api/ の下は読み取り API、/ はひな形の 1 ページ、知らない道は 404（JSON）。
#[must_use]
pub fn route<R: ProjectReader>(
    request: &Request,
    open: &impl Fn() -> Result<R, Error>,
    codec: &impl ImageCodec,
) -> Response {
    match request.path.as_str() {
        "/" | "/index.html" => Response::html(INDEX_HTML),
        path if path.starts_with("/api/") => handle(request, open, codec),
        _ => Response::error(404, "not_found", "その道はありません"),
    }
}

#[cfg(test)]
mod tests {
    use super::{handler, route};
    use crate::testing::{FakeCodec, MemorySource, get};
    use paint_usecase::error::Error;

    fn open() -> Result<MemorySource, Error> {
        Ok(MemorySource::sample())
    }

    #[test]
    fn ルートは_html_を返し_外のサイトを読み込まない() {
        for path in ["/", "/index.html"] {
            let response = route(&get(path, ""), &open, &FakeCodec);
            let text = String::from_utf8_lossy(&response.body).into_owned();

            assert_eq!(response.status, 200);
            assert!(response.content_type.starts_with("text/html"));
            assert!(!text.contains("http://") && !text.contains("https://"));
        }
    }

    #[test]
    fn 知らない道は_404_の_json() {
        for path in ["/nothing", "/api", "/api/nothing", "/apix/project"] {
            let response = route(&get(path, ""), &open, &FakeCodec);
            let value: serde_json::Value =
                serde_json::from_slice(&response.body).expect("本文は JSON");

            assert_eq!(response.status, 404, "{path}");
            assert_eq!(value["error"]["kind"], "not_found", "{path}");
        }
    }

    #[test]
    fn 組み立てた_handler_が_api_に答える() {
        let handle = handler(open, FakeCodec);

        let response = handle(&get("/api/project", ""));

        assert_eq!(response.status, 200);
    }
}
