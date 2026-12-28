// 道ごとの返事。Host とメソッドの検査は、ここに来る前に guard が済ませている。
// crate::api は、同じクレートの api.rs。
use crate::api::handle;
// assets は、埋め込んだ画面（assets.rs）。EMBEDDED はその表、serve は道に合うファイルの返事を作る関数。
use crate::assets::{EMBEDDED, serve};
// Events は、SSE の設定（events.rs）。
use crate::events::Events;
use crate::http::{Request, Response};
// Handler は、server.rs の「道に合う返事を作る関数」の型（Arc<dyn Fn(&Request) -> Response + Send + Sync>）。
use crate::server::Handler;
use paint_usecase::codec::ImageCodec;
use paint_usecase::error::Error;
use paint_usecase::store::ProjectReader;
// Arc は、値を複数のスレッドで持ち合う入れ物（server.rs で説明済み）。
use std::sync::Arc;

/// 道に合う返事を作る関数を組み立てる。open は、リクエストのたびに保存を（読むだけで）開く関数、codec は PNG の読み書き。どちらも paint-cli が渡す（paint-web は paint-infra を知らない）。
// <R, O, C> は、3 つの型の引数。下の where で、それぞれが満たす約束を書く。
// events は、SSE の設定。持ち主ごと受け取って、クロージャの中に移す。
pub fn handler<R, O, C>(open: O, codec: C, events: Events) -> Handler
// where は、型の引数の約束を、あとにまとめて書く書き方。
where
    // R は、読む約束を満たす型（保存）。
    R: ProjectReader,
    // O は、保存を開く関数の型。Send + Sync は、スレッドの間で渡せて、同時に呼べるという約束。'static は、プログラムの最後まで生きられる（借りた値を含まない）という約束。接続ごとのスレッドで使うために要る。
    O: Fn() -> Result<R, Error> + Send + Sync + 'static,
    // C は、PNG の読み書きの型。同じ約束を付ける。
    C: ImageCodec + Send + Sync + 'static,
{
    // move |request| 式 は、外の変数（open と codec）の持ち主をクロージャの中に移す。それを Arc に入れて、Handler として返す。
    Arc::new(move |request: &Request| route(request, &open, &codec, &events))
}

/// 道に合う返事を作る。/api/ の下は読み取り API、そのほかは埋め込んだ画面のファイル、知らない道は 404（JSON）。
#[must_use]
// 道ごとに返事を作る。/api/ の下は api.rs の handle に渡す。
pub fn route<R: ProjectReader>(
    request: &Request,
    open: &impl Fn() -> Result<R, Error>,
    codec: &impl ImageCodec,
    events: &Events,
) -> Response {
    match request.path.as_str() {
        // match の腕に if を付けた形（ガード）。形が合って、さらに条件が true のときだけ選ばれる。path は、中の値の名前。starts_with は、先頭が合うか。
        path if path.starts_with("/api/") => handle(request, open, codec, events),
        // 画面は、埋め込んだ表と文字どおりに合う道だけ返す。合わなければ 404（index.html には落とさない）。
        // path => ... は、残り全部に合う腕（変数に名前を付けて受ける）。Option の unwrap_or_else(|| ...) は、None のときだけ、関数を呼んで代わりの値を作る。
        path => serve(EMBEDDED, path)
            .unwrap_or_else(|| Response::error(404, "not_found", "その道はありません")),
    }
}

#[cfg(test)]
mod tests {
    // テストでは、上の部分を super から使う。
    use super::{handler, route};
    use crate::testing::{FakeCodec, MemorySource, events, get};
    use paint_usecase::error::Error;

    // メモリ上の保存を返す関数（本物の保存の代わり）。
    fn open() -> Result<MemorySource, Error> {
        Ok(MemorySource::sample())
    }

    #[test]
    fn ルートは_html_を返し_外のサイトを読み込まない() {
        for path in ["/", "/index.html"] {
            let response = route(&get(path, ""), &open, &FakeCodec, &events());
            let text = String::from_utf8_lossy(&response.body).into_owned();

            assert_eq!(response.status, 200);
            assert!(response.content_type.starts_with("text/html"));
            assert!(!text.contains("http://") && !text.contains("https://"));
        }
    }

    #[test]
    fn 知らない道は_404_の_json() {
        for path in ["/nothing", "/api", "/api/nothing", "/apix/project"] {
            let response = route(&get(path, ""), &open, &FakeCodec, &events());
            let value: serde_json::Value =
                serde_json::from_slice(&response.body).expect("本文は JSON");

            assert_eq!(response.status, 404, "{path}");
            assert_eq!(value["error"]["kind"], "not_found", "{path}");
        }
    }

    #[test]
    fn さかのぼる道は_404_の_json_で_画面のファイルを返さない() {
        // %2e は . のエンコード。サーバーは道を戻さずに文字どおり扱うので、表に無く 404 になる。
        for path in [
            "/../index.html",
            "/%2e%2e/index.html",
            "/assets/../index.html",
        ] {
            let response = route(&get(path, ""), &open, &FakeCodec, &events());
            let value: serde_json::Value =
                serde_json::from_slice(&response.body).expect("本文は JSON");

            assert_eq!(response.status, 404, "{path}");
            assert_eq!(value["error"]["kind"], "not_found", "{path}");
        }
    }

    #[test]
    fn 組み立てた_handler_が_api_に答える() {
        // 関数 open も、そのまま値として handler に渡せる。
        let handle = handler(open, FakeCodec, events());

        let response = handle(&get("/api/project", ""));

        assert_eq!(response.status, 200);
    }
}
