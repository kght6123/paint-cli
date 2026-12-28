// HTTP の読み取りと書き出し。リクエストの文字は httparse で読み、返事は自分で書く。接続は 1 回の返事で閉じる（Connection: close）ので、本文の長さの食い違いで次のリクエストが紛れ込む心配が無い。
use serde_json::json;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

// 見出し全体（1 行目と見出し）の上限。超えたら 431。
const MAX_HEAD_BYTES: usize = 16 * 1024;
// 見出しの数の上限。超えたら 431。
const MAX_HEADERS: usize = 64;
// 返事のあとで、残りの入力を捨てて待つ時間と量の上限（本文つきのリクエストに 405 を返したとき、閉じる時の RST で返事が消えないように）。
const DRAIN_BYTES: u64 = 64 * 1024;
const DRAIN_TIME: Duration = Duration::from_secs(1);

// すべての返事に付ける、セキュリティの見出し。CORS（Access-Control-*）は付けない。
// CSP は、自分のオリジン以外から何も読み込ませない（外部 CDN も、埋め込みも、フォームの送信先も）。
const SECURITY_HEADERS: &str = "Content-Security-Policy: default-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\nCache-Control: no-store\r\nCross-Origin-Resource-Policy: same-origin\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n";

// リクエストを読めなかった理由。Closed は、相手が途中で切った・遅すぎた（返事は書かない）。
pub enum ReadFailure {
    Closed,
    Malformed,
    TooLarge,
}

// 読み取ったリクエスト。hosts は Host の見出しの値を全部（ちょうど 1 つが正しい）。query は ? の後ろ（無ければ空）。
pub struct Request {
    pub hosts: Vec<String>,
    pub method: String,
    pub path: String,
    pub query: String,
}

// 返事。extra は、状態ごとの追加の見出し（Allow など）。
pub struct Response {
    pub body: Vec<u8>,
    pub content_type: &'static str,
    pub extra: Vec<(&'static str, &'static str)>,
    pub status: u16,
}

impl Response {
    // JSON のエラーの返事。{"error":{"kind":…,"message":…}}。message は呼ぶ側が決めた文字だけを入れる（リクエストの値は入れない）。
    #[must_use]
    pub fn error(status: u16, kind: &str, message: &str) -> Self {
        let body = json!({ "error": { "kind": kind, "message": message } }).to_string();

        Self {
            body: body.into_bytes(),
            content_type: "application/json; charset=utf-8",
            extra: Vec::new(),
            status,
        }
    }

    #[must_use]
    pub fn html(body: &str) -> Self {
        Self {
            body: body.as_bytes().to_vec(),
            content_type: "text/html; charset=utf-8",
            extra: Vec::new(),
            status: 200,
        }
    }
}

// 返事のあとの後始末。書く側を閉じて（FIN を送る）、相手が送り終えていない分を少しだけ捨てて読む。
pub fn finish(stream: &mut TcpStream) {
    // 失敗しても、すでに切れているだけなので、続けて閉じる。
    let closed = stream.shutdown(Shutdown::Write);
    if closed.is_ok() && stream.set_read_timeout(Some(DRAIN_TIME)).is_ok() {
        let _ = io::copy(&mut Read::take(&*stream, DRAIN_BYTES), &mut io::sink());
    }
}

// リクエストの見出しまでを読む。本文は読まない（書き込みの口が無いので、使わない）。deadline を過ぎたら、遅い相手として切る。
pub fn read_request(stream: &mut impl Read, deadline: Instant) -> Result<Request, ReadFailure> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 2048];

    loop {
        let read = stream.read(&mut chunk).map_err(|_| ReadFailure::Closed)?;
        if read == 0 || Instant::now() > deadline {
            return Err(ReadFailure::Closed);
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(parsed) = parse(&buffer) {
            return parsed;
        }
        if buffer.len() > MAX_HEAD_BYTES {
            return Err(ReadFailure::TooLarge);
        }
    }
}

// 返事を書く。head_only のときは、見出しだけ（HEAD。Content-Length は GET と同じ）。
pub fn write_response(
    stream: &mut impl Write,
    response: &Response,
    head_only: bool,
) -> io::Result<()> {
    let extra: String = response
        .extra
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n{SECURITY_HEADERS}{extra}\r\n",
        response.status,
        reason(response.status),
        response.content_type,
        response.body.len()
    );
    stream.write_all(head.as_bytes())?;
    if !head_only {
        stream.write_all(&response.body)?;
    }

    stream.flush()
}

// 見出しが全部そろっていればリクエストにする。まだ足りなければ None（もっと読む）。
fn parse(buffer: &[u8]) -> Option<Result<Request, ReadFailure>> {
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut parsed = httparse::Request::new(&mut headers);

    match parsed.parse(buffer) {
        Ok(httparse::Status::Complete(_)) => Some(to_request(&parsed)),
        Ok(httparse::Status::Partial) => None,
        Err(httparse::Error::TooManyHeaders) => Some(Err(ReadFailure::TooLarge)),
        Err(_) => Some(Err(ReadFailure::Malformed)),
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

// httparse の結果から、自分の Request を作る。HTTP/1.0 と 1.1 だけ受ける。
fn to_request(parsed: &httparse::Request) -> Result<Request, ReadFailure> {
    let (Some(method), Some(target), Some(0 | 1)) = (parsed.method, parsed.path, parsed.version)
    else {
        return Err(ReadFailure::Malformed);
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let hosts = parsed
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("host"))
        .map(|header| String::from_utf8_lossy(header.value).trim().to_string())
        .collect();

    Ok(Request {
        hosts,
        method: method.to_string(),
        path: path.to_string(),
        query: query.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::{ReadFailure, Request, Response, read_request, write_response};
    use std::io::{self, Read};
    use std::time::{Duration, Instant};

    // 1 回の read で、決まった数のバイトだけ返す読み手（途中で切れた入力を作る）。
    struct Trickle<'a> {
        bytes: &'a [u8],
        step: usize,
    }

    impl Read for Trickle<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let count = self.step.min(self.bytes.len()).min(buffer.len());
            buffer[..count].copy_from_slice(&self.bytes[..count]);
            self.bytes = &self.bytes[count..];
            Ok(count)
        }
    }

    fn read(text: &[u8], step: usize) -> Result<Request, ReadFailure> {
        read_request(
            &mut Trickle { bytes: text, step },
            Instant::now() + Duration::from_secs(5),
        )
    }

    fn written(response: &Response, head_only: bool) -> String {
        let mut out = Vec::new();
        write_response(&mut out, response, head_only).expect("メモリへの書き込みは失敗しない");

        String::from_utf8(out).expect("UTF-8")
    }

    #[test]
    fn 見出しからメソッド_道_問い合わせ_host_を読む() {
        let request = read(
            b"GET /api/diff?from=cp-0001&to=cp-0002 HTTP/1.1\r\nHost: 127.0.0.1:8787\r\nAccept: */*\r\n\r\n",
            4096,
        )
        .ok()
        .expect("読めるはず");

        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/api/diff");
        assert_eq!(request.query, "from=cp-0001&to=cp-0002");
        assert_eq!(request.hosts, vec!["127.0.0.1:8787".to_string()]);
    }

    #[test]
    fn バイトが1つずつ届いても_見出しがそろうまで読み続ける() {
        let request = read(b"HEAD / HTTP/1.0\r\nhost: a\r\nHOST: b\r\n\r\n", 1)
            .ok()
            .expect("読めるはず");

        assert_eq!(request.method, "HEAD");
        assert_eq!(request.hosts, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn 壊れたリクエストと_対応しない版は_malformed() {
        for text in [
            &b"hello\r\n\r\n"[..],
            b"GET / HTTP/2.0\r\n\r\n",
            b"GET / HTTP/1.1\r\nBad Header\r\n\r\n",
            b"\x00\x01\x02\r\n\r\n",
        ] {
            assert!(matches!(read(text, 4096), Err(ReadFailure::Malformed)));
        }
    }

    #[test]
    fn 大きすぎる見出しと多すぎる見出しは_too_large() {
        let big = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(20_000));
        let many = format!("GET / HTTP/1.1\r\n{}\r\n", "A: b\r\n".repeat(100));

        assert!(matches!(
            read(big.as_bytes(), 4096),
            Err(ReadFailure::TooLarge)
        ));
        assert!(matches!(
            read(many.as_bytes(), 4096),
            Err(ReadFailure::TooLarge)
        ));
    }

    #[test]
    fn 途中で切れたら_closed_で返事は書かない() {
        assert!(matches!(
            read(b"GET / HTTP/1.1\r\nHost: a", 4096),
            Err(ReadFailure::Closed)
        ));
    }

    #[test]
    fn 期限を過ぎたら_closed() {
        let result = read_request(
            &mut Trickle {
                bytes: b"GET / HTTP/1.1\r\nHost: a\r\n\r\n",
                step: 1,
            },
            Instant::now() - Duration::from_secs(1),
        );

        assert!(matches!(result, Err(ReadFailure::Closed)));
    }

    #[test]
    fn 返事は長さと_セキュリティの見出しを持ち_cors_の見出しは持たない() {
        let text = written(&Response::html("abc"), false);

        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Content-Length: 3\r\n"));
        assert!(text.contains("Connection: close\r\n"));
        assert!(text.contains("Content-Security-Policy: default-src 'self'"));
        assert!(text.contains("X-Content-Type-Options: nosniff\r\n"));
        assert!(!text.to_ascii_lowercase().contains("access-control-"));
        assert!(text.ends_with("\r\n\r\nabc"));
    }

    #[test]
    fn head_は同じ長さの見出しだけを書く() {
        let text = written(&Response::html("abc"), true);

        assert!(text.contains("Content-Length: 3\r\n"));
        assert!(text.ends_with("\r\n\r\n"));
    }

    #[test]
    fn エラーの返事は_json_で_追加の見出しも書く() {
        let mut response = Response::error(405, "method_not_allowed", "だめ");
        response.extra.push(("Allow", "GET, HEAD"));

        let text = written(&response, false);

        assert!(text.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"));
        assert!(text.contains("Allow: GET, HEAD\r\n"));
        assert!(text.contains("application/json"));
        assert!(text.ends_with(r#"{"error":{"kind":"method_not_allowed","message":"だめ"}}"#));
    }
}
