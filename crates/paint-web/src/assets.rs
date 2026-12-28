//! バイナリに埋め込んだ画面（web/ の vp build の出力）を返す。表は build.rs が作る。道は表と文字どおりに照らすだけで、ファイルシステムは見ない。
use crate::http::Response;

/// 画面が埋め込まれていないビルド（web/dist が無い）のときの案内。
const FALLBACK_HTML: &str = "<!doctype html>\n<html lang=\"ja\">\n<head>\n<meta charset=\"utf-8\">\n<title>paint serve</title>\n</head>\n<body>\n<p>画面が埋め込まれていません。web/ で vp build してから、cargo build をやり直してください。</p>\n</body>\n</html>\n";

/// build.rs が web/dist から作った表。
pub const EMBEDDED: Files<'static> = include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

/// 埋め込んだファイルの表。名前は「/」で始まる道（例: /assets/index-xxxx.js）。
pub type Files<'a> = &'a [(&'a str, &'a [u8])];

/// 道に合うファイルの返事。無ければ None（index.html に落とさない）。表が空のときだけ、/ に案内の HTML を返す。
#[must_use]
pub fn serve(files: Files<'_>, path: &str) -> Option<Response> {
    let key = if path == "/" { "/index.html" } else { path };
    let found = files.iter().find(|(name, _)| *name == key);
    let fallback = files.is_empty() && key == "/index.html";
    if fallback {
        return Some(Response::html(FALLBACK_HTML));
    }

    found.map(|(name, body)| Response::file(body, content_type(name)))
}

fn content_type(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);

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

    const INDEX: &[u8] = b"<!doctype html><div id=\"root\"></div>";
    const SCRIPT: &[u8] = b"export{};";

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
            assert!(serve(sample(), path).is_none(), "{path:?}");
        }
    }

    #[test]
    fn 表が空なら_ルートだけ案内の_html_を返す() {
        let root = serve(&[], "/").expect("/");
        let text = String::from_utf8_lossy(&root.body).into_owned();

        assert_eq!(root.status, 200);
        assert!(root.content_type.starts_with("text/html"));
        assert!(text.contains("vp build"));
        assert!(serve(&[], "/assets/index-abc.js").is_none());
    }

    #[test]
    fn 埋め込んだ表の名前は_で始まり_重ならず_さかのぼらない() {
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
