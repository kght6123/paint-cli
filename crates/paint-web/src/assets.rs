//! バイナリに埋め込んだ画面（web/ の vp build の出力）を返す。表は build.rs が作る。道は表と文字どおりに照らすだけで、ファイルシステムは見ない。
// crate は、このクレート（paint-web）の一番上。http.rs の Response（返事の型）を使う。
use crate::http::Response;

// const は変わらない値。&str は借りた文字列。\n は改行、\" は文字列の中の引用符。
/// 画面が埋め込まれていないビルド（web/dist が無い）のときの案内。
const FALLBACK_HTML: &str = "<!doctype html>\n<html lang=\"ja\">\n<head>\n<meta charset=\"utf-8\">\n<title>paint serve</title>\n</head>\n<body>\n<p>画面が埋め込まれていません。web/ で vp build してから、cargo build をやり直してください。</p>\n</body>\n</html>\n";

// include!("ファイル") は、そのファイルの中身を、その場に書いたものとして取り込む。env!("OUT_DIR") は、ビルドのときの環境変数（build.rs の出力先）、concat! は文字をつなぐ。取り込むのは build.rs が書いた &[ (道, バイト), ... ] という 1 つの式。
// 'static は、プログラムの最後まで生きる印。バイナリに埋め込んだバイトは、ずっとある。
/// build.rs が web/dist から作った表。
pub const EMBEDDED: Files<'static> = include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

// type は型の別名。Files<'a> は、「道（文字）とバイトの組」の並びを借りた型。'a は、借りた値がいつまで生きるかの名前（ライフタイム）。&'a [u8] は、バイトの並びを借りた型。
/// 埋め込んだファイルの表。名前は「/」で始まる道（例: /assets/index-xxxx.js）。
pub type Files<'a> = &'a [(&'a str, &'a [u8])];

/// 道に合うファイルの返事。無ければ None（index.html に落とさない）。表が空のときだけ、/ に案内の HTML を返す。
#[must_use]
// Option<Response> は、返事があれば Some、無ければ None。'_ は、ライフタイムをコンパイラにまかせる印。
pub fn serve(files: Files<'_>, path: &str) -> Option<Response> {
    // if を式として使う。ルートの道は、index.html のことにする。
    let key = if path == "/" { "/index.html" } else { path };
    // find(|(name, _)| 条件) は、条件に合う最初の要素（なければ None）。(name, _) は組を分けて受け取り、_ は使わない方を捨てる。*name は、借りた文字の中身。道は文字どおりに比べるだけで、/../ や %2e%2e も、ただの文字なので表に無く、見つからない。
    let found = files.iter().find(|(name, _)| *name == key);
    // is_empty() は、空か。&& は「かつ」。
    let fallback = files.is_empty() && key == "/index.html";
    if fallback {
        return Some(Response::html(FALLBACK_HTML));
    }

    // return は、その場で関数を抜けて値を返す。Option の map は、Some のときだけ中身を変える（None はそのまま None）。
    found.map(|(name, body)| Response::file(body, content_type(name)))
}

// ファイルの名前の最後の . のあと（拡張子）で、Content-Type を決める。&'static str は、プログラムの最後まである文字（直接書いた "..."）。
fn content_type(name: &str) -> &'static str {
    // rsplit_once('.') は、右から数えて最初の . で 2 つに分ける（無ければ None）。map_or("", ...) は、None なら空の文字、Some なら . の後ろ。
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    // match は、値の形ごとに分ける。"js" | "mjs" の | は「または」。_ は、残り全部。知らない種類は octet-stream（中身は不明のバイト）にする。

    match extension {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::{EMBEDDED, Files, serve};

    // b"..." は、バイトの並びの直接の書き方（&[u8; N]）。
    const INDEX: &[u8] = b"<!doctype html><div id=\"root\"></div>";
    const SCRIPT: &[u8] = b"export{};";

    // 「&[ ... ]」は、並びを借りた形。() で囲んだ (道, バイト) の組を並べる。表は、テストの中だけの見本。
    fn sample() -> Files<'static> {
        &[
            ("/index.html", INDEX),
            ("/assets/index-abc.js", SCRIPT),
            ("/assets/index-abc.css", b"a{}"),
            ("/assets/logo.svg", b"<svg/>"),
            ("/assets/logo.png", b"png"),
            ("/assets/data.json", b"{}"),
            ("/assets/font.woff2", b"font"),
            ("/assets/blob.bin", b"bin"),
            ("/assets/noext", b"x"),
        ]
    }

    #[test]
    fn ファイルの種類ごとに_content_type_を返す() {
        // [ ( , ), ... ] は、組の配列。for (path, expected) in ... は、組を 2 つの名前に分けて順に回す。
        let cases = [
            ("/index.html", "text/html; charset=utf-8"),
            ("/assets/index-abc.js", "text/javascript; charset=utf-8"),
            ("/assets/index-abc.css", "text/css; charset=utf-8"),
            ("/assets/logo.svg", "image/svg+xml"),
            ("/assets/logo.png", "image/png"),
            ("/assets/data.json", "application/json; charset=utf-8"),
            ("/assets/font.woff2", "font/woff2"),
            ("/assets/blob.bin", "application/octet-stream"),
            ("/assets/noext", "application/octet-stream"),
        ];

        for (path, expected) in cases {
            // expect(文字) は、None なら、その文字を出して止まる（テストの中だけ許している）。
            let response = serve(sample(), path).expect(path);

            assert_eq!(response.status, 200, "{path}");
            assert_eq!(response.content_type, expected, "{path}");
        }
    }

    #[test]
    fn ルートと_index_html_は同じ画面で_本文は表のバイトそのまま() {
        for path in ["/", "/index.html"] {
            let response = serve(sample(), path).expect(path);

            assert_eq!(response.body, INDEX, "{path}");
        }
        // |r| r.body は、返事から本文だけ取り出す関数。SCRIPT.to_vec() は、借りたバイトを Vec<u8> に複製する。
        assert_eq!(
            serve(sample(), "/assets/index-abc.js").map(|r| r.body),
            Some(SCRIPT.to_vec())
        );
    }

    #[test]
    fn 表に無い道は_index_html_に落とさず_none() {
        for path in [
            "/nothing",
            "/assets",
            "/assets/",
            "/assets/missing.js",
            "/index.htm",
            "/spa/route",
            "",
        ] {
            assert!(serve(sample(), path).is_none(), "{path}");
        }
    }

    #[test]
    fn さかのぼる道と_エンコードした道は表に無いので_見つからない() {
        for path in [
            "/../index.html",
            "/assets/../index.html",
            "/assets/../../Cargo.toml",
            "/%2e%2e/index.html",
            "/assets/%2e%2e/index.html",
            "/%2E%2E/%2E%2E/etc/passwd",
            "/assets%2findex-abc.js",
            "//index.html",
            "/assets//index-abc.js",
            "/assets/./index-abc.js",
            "\\index.html",
            "/index.html\0",
            "/assets/index-abc.js/",
        ] {
            // {path:?} は、制御文字（\0）も見える形で出す。
            assert!(serve(sample(), path).is_none(), "{path:?}");
        }
    }

    #[test]
    fn 表が空なら_ルートだけ案内の_html_を返す() {
        // &[] は、空の表。型は serve の引数から決まる。
        let root = serve(&[], "/").expect("/");
        let text = String::from_utf8_lossy(&root.body).into_owned();

        assert_eq!(root.status, 200);
        assert!(root.content_type.starts_with("text/html"));
        assert!(text.contains("vp build"));
        assert!(serve(&[], "/assets/index-abc.js").is_none());
    }

    #[test]
    fn 埋め込んだ表の名前は_で始まり_重ならず_さかのぼらない() {
        // EMBEDDED.iter().map(|(name, _)| *name).collect() は、表から道だけを取り出して並びにする。sort_unstable で並べ、dedup で、隣り合う同じ値を 1 つにする。長さが変わらなければ、重なりは無い。
        let mut names: Vec<&str> = EMBEDDED.iter().map(|(name, _)| *name).collect();
        let total = names.len();
        names.sort_unstable();
        names.dedup();

        assert_eq!(names.len(), total);
        for name in names {
            assert!(name.starts_with('/'), "{name}");
            assert!(!name.contains("/../") && !name.contains("//"), "{name}");
        }
    }
}
