// 入口の検査。DNS リバインディング対策の Host の検証と、閲覧専用を守るメソッドの制限。どちらも、道を調べる前に通す。
use crate::http::{Request, Response};

// 通すメソッド。これ以外（POST・PUT・DELETE・PATCH・OPTIONS など）は 405。
const ALLOWED_METHODS: [&str; 2] = ["GET", "HEAD"];

// 許可する Host の一覧（小文字にそろえて持つ）。
pub struct Guard {
    allowed: Vec<String>,
}

impl Guard {
    // port は、待ち受けているポート。127.0.0.1:port と localhost:port に、--allow-host の名前を足す。
    #[must_use]
    pub fn new(port: u16, allow_hosts: &[String]) -> Self {
        let mut allowed = vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")];
        allowed.extend(allow_hosts.iter().map(|host| host.to_ascii_lowercase()));

        Self { allowed }
    }

    // 通さないときは、その返事を返す。順番は Host → メソッド（許可されていない Host には、メソッドの結果も教えない）。
    #[must_use]
    pub fn check(&self, request: &Request) -> Option<Response> {
        if !self.host_allowed(request) {
            return Some(Response::error(
                403,
                "forbidden_host",
                "この Host では使えません（--allow-host で許可してください）",
            ));
        }
        if ALLOWED_METHODS.contains(&request.method.as_str()) {
            return None;
        }

        let mut response = Response::error(
            405,
            "method_not_allowed",
            "閲覧専用です（GET と HEAD だけ使えます）",
        );
        response.extra.push(("Allow", "GET, HEAD"));
        Some(response)
    }

    // Host は、ちょうど 1 つで、一覧のどれかと（大文字小文字を区別せず）同じときだけ通す。
    fn host_allowed(&self, request: &Request) -> bool {
        let [host] = request.hosts.as_slice() else {
            return false;
        };

        self.allowed.contains(&host.to_ascii_lowercase())
    }
}

/// --allow-host の値を確かめて、小文字にして返す。ホスト名（英数字・`.`・`-`）に、あれば `:ポート` だけを許す。空・空白・`/` などは断る。
/// # Errors
/// 使えない文字が入っているとき、空のとき。
pub fn parse_allow_host(text: &str) -> Result<String, String> {
    let (name, port) = match text.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (text, None),
    };
    let name_ok = !name.is_empty()
        && name.len() <= 253
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-');
    let port_ok =
        port.is_none_or(|port| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()));
    if !name_ok || !port_ok {
        return Err(format!(
            "ホスト名（英数字・.・-）か、ホスト名:ポート にしてください: {text:?}"
        ));
    }

    Ok(text.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::{Guard, parse_allow_host};
    use crate::http::Request;

    fn request(method: &str, hosts: &[&str]) -> Request {
        Request {
            hosts: hosts.iter().map(ToString::to_string).collect(),
            method: method.to_string(),
            path: "/".to_string(),
            query: String::new(),
        }
    }

    fn status(guard: &Guard, request: &Request) -> Option<u16> {
        guard.check(request).map(|response| response.status)
    }

    #[test]
    fn 許可された_host_の_get_と_head_は通る() {
        let guard = Guard::new(8787, &["paint.example.ts.net".to_string()]);

        for host in ["127.0.0.1:8787", "localhost:8787", "paint.example.ts.net"] {
            assert_eq!(status(&guard, &request("GET", &[host])), None, "{host}");
            assert_eq!(status(&guard, &request("HEAD", &[host])), None, "{host}");
        }
    }

    #[test]
    fn host_は大文字小文字を区別せずに比べる() {
        let guard = Guard::new(8787, &["Paint.Example.ts.net".to_string()]);

        assert_eq!(
            status(&guard, &request("GET", &["PAINT.example.TS.net"])),
            None
        );
        assert_eq!(status(&guard, &request("GET", &["LocalHost:8787"])), None);
    }

    #[test]
    fn 一覧に無い_host_は_403() {
        let guard = Guard::new(8787, &[]);
        let hosts = [
            "evil.example",
            "127.0.0.1",
            "127.0.0.1:8788",
            "localhost",
            "127.0.0.1:8787.evil.example",
            "evil.example:8787",
            "",
        ];

        for host in hosts {
            assert_eq!(
                status(&guard, &request("GET", &[host])),
                Some(403),
                "{host:?}"
            );
        }
    }

    #[test]
    fn host_が無いか_2_つ以上あれば_403() {
        let guard = Guard::new(8787, &[]);

        assert_eq!(status(&guard, &request("GET", &[])), Some(403));
        assert_eq!(
            status(
                &guard,
                &request("GET", &["127.0.0.1:8787", "127.0.0.1:8787"])
            ),
            Some(403)
        );
        assert_eq!(
            status(&guard, &request("GET", &["127.0.0.1:8787", "evil.example"])),
            Some(403)
        );
    }

    #[test]
    fn get_と_head_以外は_405_で_allow_を返す() {
        let guard = Guard::new(8787, &[]);

        for method in [
            "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "TRACE", "CONNECT", "get", "",
        ] {
            let response = guard
                .check(&request(method, &["127.0.0.1:8787"]))
                .map(|response| (response.status, response.extra));

            assert_eq!(
                response,
                Some((405, vec![("Allow", "GET, HEAD")])),
                "{method:?}"
            );
        }
    }

    #[test]
    fn 許可されていない_host_は_メソッドより先に断る() {
        let guard = Guard::new(8787, &[]);

        assert_eq!(
            status(&guard, &request("POST", &["evil.example"])),
            Some(403)
        );
    }

    #[test]
    fn allow_host_は_ホスト名かホスト名とポートだけを受け付ける() {
        assert_eq!(
            parse_allow_host("Paint.Example.ts.net"),
            Ok("paint.example.ts.net".to_string())
        );
        assert_eq!(parse_allow_host("mac:8443"), Ok("mac:8443".to_string()));
        for bad in [
            "",
            ":80",
            "a:",
            "a:b",
            "a b",
            "a/b",
            "a@b",
            "a\r\nb",
            "日本語",
            "[::1]",
            "a:1:2",
        ] {
            assert!(parse_allow_host(bad).is_err(), "{bad:?}");
        }
    }
}
