// 本物の paint serve を、空の一時フォルダで動かして、実際に HTTP のリクエストを送って確かめる（E2E）。
use std::fs;
// BufRead は、1 行ずつ読む read_line を使うための trait。BufReader は、読み込みをためて行ごとに読めるようにする入れ物。
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
// Child は、起動した別のプログラム（子のプロセス）。Stdio は、標準出力などのつなぎ方（piped は、こちらで読めるようにつなぐ、null は捨てる）。
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

// 画像の大きさ（2×2）。
const SIZE: u32 = 2;

// 大きい絵のサイズ（辺の画素数）。読み取りに時間がかかるようにして、書き込みと重なりやすくする。
const LARGE: u32 = 400;

// paint serve を動かしている間の入れ物。フォルダと、子のプロセスと、待ち受けのポートを持つ。
// paint serve を動かしている間の入れ物。Drop で、必ず止めて、フォルダも消す。
struct Served {
    child: Child,
    dir: PathBuf,
    port: u16,
}

// サーバーの返事。見出しの名前は小文字にそろえて持つ。
struct Reply {
    body: Vec<u8>,
    headers: Vec<(String, String)>,
    status: u16,
}

impl Served {
    // 空のフォルダを作り、init して、paint serve --port 0 を起動する。最初の 1 行（JSON）から、OS が決めたポートを読む。
    // spawn で子のプロセスを起動し、標準出力の最初の 1 行（JSON）から、OS が選んだポートを読む。take() は、Option の中身を取り出して、元を None にする。
    fn start(label: &str, extra: &[&str]) -> Self {
        Self::start_in(label, extra, false, SIZE)
    }

    // 大きい絵（size×size）で履歴つき。重い読み取りを続けるテスト用。
    // start_in に、画像の大きさ（size）を渡す。start と start_with_history は SIZE（2）を渡す。
    fn start_sized(label: &str, size: u32) -> Self {
        Self::start_in(label, &[], true, size)
    }

    // 履歴つき: 赤い 2×2 の絵を init し、範囲 r1（全面）を作って cp-0001（赤）、緑に塗って cp-0002（緑）を残してから起動する。
    fn start_with_history(label: &str) -> Self {
        Self::start_in(label, &[], true, SIZE)
    }

    fn start_in(label: &str, extra: &[&str], history: bool, size: u32) -> Self {
        let dir = std::env::temp_dir().join(format!("paint-serve-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap_or_else(|error| panic!("作れません: {error}"));
        write_png(&dir.join("in.png"), size);
        run_paint(&dir, &["init", "--from", "in.png"]);
        if history {
            make_history(&dir, size);
        }
        let mut child = spawn_serve(&dir, extra);
        let stdout = child
            .stdout
            .take()
            .unwrap_or_else(|| panic!("標準出力がありません"));
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .unwrap_or_else(|error| panic!("起動の 1 行を読めません: {error}"));
        let value: serde_json::Value = serde_json::from_str(line.trim_end())
            .unwrap_or_else(|error| panic!("起動の 1 行が JSON ではありません: {error}: {line}"));
        // as_u64() は JSON の数を u64 にする（数でなければ None）。and_then で u16 に変える。try_from は、入りきらなければ Err。
        let port = value["port"]
            .as_u64()
            .and_then(|port| u16::try_from(port).ok())
            .unwrap_or_else(|| panic!("port がありません: {line}"));

        Self { child, dir, port }
    }

    // Host を指定して、GET を送る。
    fn get_with_host(&self, path: &str, host: &str) -> Reply {
        self.raw(&format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
        ))
    }

    // 許可された Host（127.0.0.1:ポート）で GET を送る。
    fn get(&self, path: &str) -> Reply {
        self.get_with_host(path, &format!("127.0.0.1:{}", self.port))
    }

    // 好きな文字を、そのまま送って、返事を最後まで読む（サーバーは返事のあとで接続を閉じる）。
    // TcpStream::connect で、本物のサーバーにつなぎ、書いた文字をそのまま送る。サーバーは返事のあとで接続を閉じるので、read_to_end で終わりまで読める。
    fn raw(&self, request: &str) -> Reply {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port))
            .unwrap_or_else(|error| panic!("つながりません: {error}"));
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap_or_else(|error| panic!("タイムアウトを決められません: {error}"));
        stream
            .write_all(request.as_bytes())
            .unwrap_or_else(|error| panic!("送れません: {error}"));
        let mut bytes = Vec::new();
        stream
            .read_to_end(&mut bytes)
            .unwrap_or_else(|error| panic!("読めません: {error}"));

        parse_reply(&bytes)
    }
}

// 値が捨てられるときに自動で動く。kill で子を止め、wait で終わるのを待つ。
// SSE の接続。見出しを読んだあとの本文を、イベントの区切り（空行）ごとに取り出す。
struct EventStream {
    buffer: String,
    reply_head: String,
    stream: TcpStream,
}

impl EventStream {
    // GET /api/events を送って、見出しの終わりまで読む（本文は、next で 1 イベントずつ）。
    fn open(port: u16, host: &str, method: &str) -> Self {
        let mut stream = TcpStream::connect(("127.0.0.1", port))
            .unwrap_or_else(|error| panic!("つながりません: {error}"));
        stream
            .write_all(format!("{method} /api/events HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes())
            .unwrap_or_else(|error| panic!("送れません: {error}"));
        let mut events = Self {
            buffer: String::new(),
            reply_head: String::new(),
            stream,
        };
        events.read_head();

        events
    }

    fn status(&self) -> u16 {
        self.reply_head
            .split(' ')
            .nth(1)
            .and_then(|code| code.parse().ok())
            .unwrap_or(0)
    }

    // 次のイベント（コメントの行は飛ばす）。wait の間に届かなければ None。相手が閉じても None。
    fn next(&mut self, wait: Duration) -> Option<(String, serde_json::Value)> {
        let deadline = std::time::Instant::now() + wait;
        loop {
            while let Some(end) = self.buffer.find("\n\n") {
                let block: String = self.buffer.drain(..end + 2).collect();
                if let Some(event) = parse_event(&block) {
                    return Some(event);
                }
            }
            let left = deadline.checked_duration_since(std::time::Instant::now())?;
            self.stream
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))
                .ok()?;
            let mut chunk = [0_u8; 1024];
            match self.stream.read(&mut chunk) {
                Ok(0) | Err(_) => return None,
                Ok(count) => self
                    .buffer
                    .push_str(&String::from_utf8_lossy(&chunk[..count])),
            }
        }
    }

    fn read_head(&mut self) {
        self.stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap_or_else(|error| panic!("タイムアウトを決められません: {error}"));
        let mut chunk = [0_u8; 1024];
        while !self.buffer.contains("\r\n\r\n") {
            let count = self.stream.read(&mut chunk).unwrap_or(0);
            if count == 0 {
                break;
            }
            self.buffer
                .push_str(&String::from_utf8_lossy(&chunk[..count]));
        }
        let (head, rest) = self
            .buffer
            .split_once("\r\n\r\n")
            .map_or((String::new(), String::new()), |(head, rest)| {
                (head.to_string(), rest.to_string())
            });
        self.reply_head = head;
        self.buffer = rest;
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

// イベント 1 つ分の文字（event: と data: の行）を、(名前, data の JSON) にする。コメント（: で始まる行だけ）は None。
fn parse_event(block: &str) -> Option<(String, serde_json::Value)> {
    let name = block
        .lines()
        .find_map(|line| line.strip_prefix("event: "))?;
    let data = block.lines().find_map(|line| line.strip_prefix("data: "))?;

    Some((name.to_string(), serde_json::from_str(data).ok()?))
}

// フォルダを「いまのフォルダ」にして paint を動かし、成功を確かめる。
fn run_paint(dir: &Path, args: &[&str]) {
    let output = Command::new(env!("CARGO_BIN_EXE_paint"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|error| panic!("paint を起動できません: {error}"));
    assert!(output.status.success(), "paint {args:?} が失敗しました");
}

// 履歴を作る。範囲 r1 は画像の全面。
fn make_history(dir: &Path, size: u32) {
    let polygon = format!("0,0 {size},0 {size},{size} 0,{size}");
    run_paint(
        dir,
        &["region", "add", "--polygon", &polygon, "--feather", "0"],
    );
    run_paint(dir, &["checkpoint", "赤"]);
    run_paint(dir, &["fill", "--region", "r1", "--color", "#00ff00"]);
    run_paint(dir, &["checkpoint", "緑"]);
}

// PNG の本文を、画素（RGBA）にする。PNG の署名で始まらなければ、テストを落とす。
fn png_pixels(body: &[u8]) -> Vec<u8> {
    assert!(body.starts_with(b"\x89PNG\r\n\x1a\n"), "PNG ではありません");
    let mut reader = png::Decoder::new(std::io::Cursor::new(body))
        .read_info()
        .unwrap_or_else(|error| panic!("PNG を読めません: {error}"));
    let mut pixels = vec![0; reader.output_buffer_size().unwrap_or(0)];
    reader
        .next_frame(&mut pixels)
        .unwrap_or_else(|error| panic!("画素を読めません: {error}"));
    pixels
}

// 本文を JSON として読む。
fn json_body(reply: &Reply) -> serde_json::Value {
    serde_json::from_slice(&reply.body)
        .unwrap_or_else(|error| panic!("JSON ではありません: {error}: {}", reply.text()))
}

// paint serve を、標準出力をつないで起動する（標準エラーは捨てる）。
fn spawn_serve(dir: &Path, extra: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_paint"))
        .args(["serve", "--port", "0"])
        .args(extra)
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|error| panic!("paint serve を起動できません: {error}"))
}

// 見本の PNG（2×2、全部不透明）を作る。png クレートは、paint-cli のテスト用の依存。
fn write_png(path: &Path, size: u32) {
    let file = fs::File::create(path).unwrap_or_else(|error| panic!("作れません: {error}"));
    let mut encoder = png::Encoder::new(file, size, size);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .unwrap_or_else(|error| panic!("ヘッダを書けません: {error}"));
    writer
        .write_image_data(&[255, 0, 0, 255].repeat((size * size) as usize))
        .unwrap_or_else(|error| panic!("画素を書けません: {error}"));
}

// 返事の文字を、状態・見出し・本文に分ける。
// windows(4) は、4 バイトずつずらして見る。\r\n\r\n（見出しの終わり）の場所を探し、前を見出し、後ろを本文にする。split(' ').nth(1) は、1 行目の 2 番目（状態の番号）。filter_map は、Some の値だけ集める。
fn parse_reply(bytes: &[u8]) -> Reply {
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("見出しの終わりがありません"));
    let head = String::from_utf8_lossy(&bytes[..split]).into_owned();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split(' ').nth(1))
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("状態の行を読めません: {head}"));
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();

    Reply {
        body: bytes[split + 4..].to_vec(),
        headers,
        status,
    }
}

// フォルダの中を、(相対パス, 中身) の一覧にする。前後で比べて、何も書き換わっていないことを見るために使う。
fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut entries = Vec::new();
    collect(root, root, &mut entries);
    entries.sort();
    entries
}

fn collect(root: &Path, path: &Path, entries: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(path).unwrap_or_else(|error| panic!("読めません: {error}")) {
        let entry = entry.unwrap_or_else(|error| panic!("読めません: {error}"));
        let name = entry
            .path()
            .strip_prefix(root)
            .unwrap_or_else(|error| panic!("相対にできません: {error}"))
            .display()
            .to_string();
        if entry.path().is_dir() {
            entries.push((name, Vec::new()));
            collect(root, &entry.path(), entries);
        } else {
            let bytes =
                fs::read(entry.path()).unwrap_or_else(|error| panic!("読めません: {error}"));
            entries.push((name, bytes));
        }
    }
}

#[test]
// テストの名前は日本語。for は、Host の組を順に試す。
fn 許可された_host_の_get_は_200_で画面を返す() {
    let served = Served::start("host-ok", &[]);

    for host in [
        format!("127.0.0.1:{}", served.port),
        format!("localhost:{}", served.port),
    ] {
        let reply = served.get_with_host("/", &host);

        assert_eq!(reply.status, 200, "Host: {host}");
        assert!(
            reply
                .header("content-type")
                .is_some_and(|value| value.starts_with("text/html")),
            "Host: {host}"
        );
        assert!(!reply.body.is_empty(), "Host: {host}");
    }
}

#[test]
fn 許可リストに無い_host_は_403_で本文を返さない() {
    let served = Served::start("host-ng", &[]);
    let port = served.port;
    let hosts = [
        "evil.example".to_string(),
        format!("evil.example:{port}"),
        "127.0.0.1".to_string(),
        format!("127.0.0.1:{}", port.wrapping_add(1)),
        format!("localhost.evil.example:{port}"),
        format!("127.0.0.1:{port}.evil.example"),
        String::new(),
    ];

    for host in hosts {
        let reply = served.get_with_host("/", &host);

        assert_eq!(reply.status, 403, "Host: {host:?}");
        assert!(reply.text().contains("forbidden_host"), "Host: {host:?}");
        assert!(!reply.text().contains("<html"), "Host: {host:?}");
    }
}

#[test]
fn host_の見出しが無い_ホストが2つあるリクエストは_403() {
    let served = Served::start("host-missing", &[]);
    let port = served.port;

    let none = served.raw("GET / HTTP/1.0\r\n\r\n");
    let twice = served.raw(&format!(
        "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nHost: evil.example\r\n\r\n"
    ));

    assert_eq!(none.status, 403);
    assert_eq!(twice.status, 403);
}

#[test]
fn allow_host_で足した名前だけが通る() {
    let served = Served::start("allow-host", &["--allow-host", "paint.example.ts.net"]);

    let added = served.get_with_host("/", "paint.example.ts.net");
    let upper = served.get_with_host("/", "PAINT.Example.TS.net");
    let other = served.get_with_host("/", "other.example.ts.net");
    let base = served.get_with_host("/", &format!("localhost:{}", served.port));

    assert_eq!(added.status, 200);
    assert_eq!(upper.status, 200);
    assert_eq!(other.status, 403);
    assert_eq!(base.status, 200);
}

#[test]
// [ ... ] の配列を順に試し、405 と Allow の見出しを確かめる。最後に、フォルダの中身が前と同じ（何も書き換わっていない）ことを確かめる。
fn 書き込みのメソッドは_405_で何も書き換えない() {
    let served = Served::start("methods", &[]);
    let before = snapshot(&served.dir);
    let port = served.port;

    for method in ["POST", "PUT", "DELETE", "PATCH", "OPTIONS", "TRACE", "FOO"] {
        let reply = served.raw(&format!(
            "{method} /api/project HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 2\r\n\r\n{{}}"
        ));

        assert_eq!(reply.status, 405, "{method}");
        assert_eq!(reply.header("allow"), Some("GET, HEAD"), "{method}");
    }

    assert_eq!(snapshot(&served.dir), before);
}

#[test]
fn head_は_get_と同じ見出しで本文だけが無い() {
    let served = Served::start("head", &[]);
    let port = served.port;

    let get = served.get("/");
    let head = served.raw(&format!(
        "HEAD / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
    ));

    assert_eq!(head.status, 200);
    assert!(head.body.is_empty());
    assert_eq!(
        head.header("content-length"),
        Some(get.body.len().to_string().as_str())
    );
    assert_eq!(head.header("content-type"), get.header("content-type"));
}

#[test]
// Origin や Access-Control-Request-* を付けたリクエスト（ブラウザの別サイトからの呼び出しに近い形）を、200・405・403・404 になる 5 通りで送り、どの返事にも access-control- で始まる見出しが無いことを確かめる。
fn どの返事にも_cors_の許可の見出しが付かない() {
    let served = Served::start("cors", &[]);
    let port = served.port;
    let origin = &format!("Origin: http://127.0.0.1:{port}\r\n");
    let evil = "Origin: http://evil.example\r\n";
    let preflight =
        "Access-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: content-type\r\n";

    let replies = [
        served.raw(&format!(
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{origin}\r\n"
        )),
        served.raw(&format!(
            "OPTIONS / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{origin}{preflight}\r\n"
        )),
        served.raw(&format!(
            "GET / HTTP/1.1\r\nHost: evil.example\r\n{evil}\r\n"
        )),
        served.raw(&format!(
            "GET /nothing HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{origin}\r\n"
        )),
        served.raw(&format!(
            "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{origin}\r\n"
        )),
    ];

    assert_eq!(
        replies.iter().map(|reply| reply.status).collect::<Vec<_>>(),
        [200, 405, 403, 404, 405]
    );
    for reply in &replies {
        assert!(
            reply
                .headers
                .iter()
                .all(|(name, _)| !name.starts_with("access-control-")),
            "見出し: {:?}",
            reply.headers
        );
    }
}

#[test]
fn セキュリティの見出しが付き_画面は外のサイトを読み込まない() {
    let served = Served::start("security", &[]);

    let reply = served.get("/");
    let text = reply.text();

    assert!(
        reply
            .header("content-security-policy")
            .is_some_and(|value| value.contains("default-src 'self'"))
    );
    assert_eq!(reply.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(reply.header("cache-control"), Some("no-store"));
    assert!(!text.contains("http://") && !text.contains("https://") && !text.contains("src=\"//"));
}

#[test]
fn 知らない道は_404_で_json_のエラーを返す() {
    let served = Served::start("not-found", &[]);

    let reply = served.get("/nothing");
    let value: serde_json::Value = serde_json::from_slice(&reply.body)
        .unwrap_or_else(|error| panic!("JSON ではありません: {error}"));

    assert_eq!(reply.status, 404);
    assert_eq!(value["error"]["kind"], "not_found");
}

#[test]
fn 壊れたリクエストは_400_大きすぎる見出しは_431() {
    let served = Served::start("malformed", &[]);

    let broken = served.raw("これは HTTP ではない\r\n\r\n");
    let huge = served.raw(&format!(
        "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Big: {}\r\n\r\n",
        "a".repeat(40_000)
    ));

    assert_eq!(broken.status, 400);
    assert_eq!(huge.status, 431);
}

#[test]
fn 起動の_1_行は_127_0_0_1_のアドレスと許可する_host_を出す() {
    let dir = std::env::temp_dir().join(format!("paint-serve-line-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap_or_else(|error| panic!("作れません: {error}"));
    write_png(&dir.join("in.png"), SIZE);
    run_paint(&dir, &["init", "--from", "in.png"]);
    let mut child = spawn_serve(&dir, &["--allow-host", "paint.example.ts.net"]);
    let stdout = child.stdout.take();
    let mut line = String::new();
    if let Some(stdout) = stdout {
        let _ = BufReader::new(stdout).read_line(&mut line);
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&dir);
    let value: serde_json::Value = serde_json::from_str(line.trim_end())
        .unwrap_or_else(|error| panic!("JSON ではありません: {error}: {line}"));

    assert_eq!(value["command"], "serve");
    assert_eq!(value["host"], "127.0.0.1");
    assert_eq!(value["url"], format!("http://127.0.0.1:{}/", value["port"]));
    assert_eq!(
        value["allow_hosts"],
        serde_json::json!(["paint.example.ts.net"])
    );
}

#[test]
// --host と、おかしな --allow-host（空・空白・/）と、範囲外のポートは、どれも引数エラー（終了コード2）。
fn host_を決める引数は無く_おかしな_allow_host_は引数エラー() {
    let dir = std::env::temp_dir().join(format!("paint-serve-args-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap_or_else(|error| panic!("作れません: {error}"));
    write_png(&dir.join("in.png"), SIZE);
    run_paint(&dir, &["init", "--from", "in.png"]);

    let codes: Vec<Option<i32>> = [
        vec!["serve", "--host", "0.0.0.0"],
        vec!["serve", "--allow-host", ""],
        vec!["serve", "--allow-host", "a b"],
        vec!["serve", "--allow-host", "a/b"],
        vec!["serve", "--allow-host", ".."],
        vec!["serve", "--allow-host", "-"],
        vec!["serve", "--allow-host", "a..b"],
        vec!["serve", "--allow-host", "mac:99999"],
        vec!["serve", "--allow-host", "mac:0"],
        vec!["serve", "--port", "70000"],
    ]
    .iter()
    .map(|args| {
        Command::new(env!("CARGO_BIN_EXE_paint"))
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap_or_else(|error| panic!("paint を起動できません: {error}"))
            .status
            .code()
    })
    .collect();
    let _ = fs::remove_dir_all(&dir);

    assert_eq!(codes, vec![Some(2); 10]);
}

#[test]
// 別のサイトからの呼び出しは、見出しの Origin や Sec-Fetch-Site で見分けて 403 にする（EventSource で枠を取られないように、/api/events も）。
fn 別のサイトからの呼び出しは_403_で本文を返さない() {
    let served = Served::start("origin", &[]);
    // (道, 足す見出し, 何を確かめるか) の 3 つ組の配列。[型; 7] は、7 個の配列。
    let cases: [(&str, &str, &str); 7] = [
        ("/", "Origin: http://evil.example", "別のサイト"),
        (
            "/api/events",
            "Origin: http://evil.example",
            "別のサイトの SSE",
        ),
        ("/", "Origin: null", "null"),
        ("/", "Origin: http://127.0.0.1:1", "別のポート"),
        ("/", "Sec-Fetch-Site: cross-site", "cross-site"),
        (
            "/",
            "Sec-Fetch-Site: same-site\r\nOrigin: http://localhost:1",
            "same-site で Origin が違う",
        ),
        (
            "/",
            "Origin: http://evil.example\r\nSec-Fetch-Site: same-origin",
            "Origin が違う same-origin",
        ),
    ];

    // for (a, b, c) in 配列 は、3 つ組をその場で分けて受け取る。format! の {extra} のように、変数の名前をそのまま {} の中に書ける。
    for (path, extra, label) in cases {
        let reply = served.raw(&format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{extra}\r\nConnection: close\r\n\r\n",
            served.port
        ));
        assert_eq!(reply.status, 403, "{label}");
        // assert! の最後の文字は、失敗したときに出す説明。どの場合かが分かる。
        assert!(reply.text().contains("forbidden_origin"), "{label}");
        assert!(
            reply.header("access-control-allow-origin").is_none(),
            "{label}"
        );
    }
}

#[test]
// 同じ出所・Origin なし・許可した名前の Origin は通る。書き込みのメソッドは、Origin が合わなければ 405 より先に 403。
fn 同じ出所と許可した名前の_origin_は通る() {
    let served = Served::start("origin-ok", &["--allow-host", "paint.example.ts.net"]);
    let port = served.port;
    // クロージャ（その場で書く無名関数）を変数に入れる。served を借りて使うので、あとで何度も呼べる。
    let send = |host: &str, extra: &str, method: &str| {
        served
            .raw(&format!(
                "{method} / HTTP/1.1\r\nHost: {host}\r\n{extra}Connection: close\r\n\r\n"
            ))
            .status
    };

    // 1 回ごとに、Host・足す見出し・メソッドを変えて送り、状態の数だけを受け取る。
    let own = send(
        &format!("127.0.0.1:{port}"),
        &format!("Origin: http://127.0.0.1:{port}\r\nSec-Fetch-Site: same-origin\r\n"),
        "GET",
    );
    let local = send(
        &format!("localhost:{port}"),
        &format!("Origin: http://localhost:{port}\r\n"),
        "GET",
    );
    let named = send(
        "paint.example.ts.net",
        "Origin: https://paint.example.ts.net\r\n",
        "GET",
    );
    let direct = send(
        &format!("127.0.0.1:{port}"),
        "Sec-Fetch-Site: none\r\n",
        "GET",
    );
    let wrong = send(
        &format!("127.0.0.1:{port}"),
        "Origin: http://evil.example\r\n",
        "POST",
    );
    let post = send(&format!("127.0.0.1:{port}"), "", "POST");

    // [200; 4] は、200 が 4 つ並んだ配列。配列どうしも assert_eq! で比べられる。
    assert_eq!([own, local, named, direct], [200; 4]);
    assert_eq!(wrong, 403);
    assert_eq!(post, 405);
}

#[test]
fn プロジェクトが無ければ終了コード3で起動しない() {
    let dir = std::env::temp_dir().join(format!("paint-serve-empty-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap_or_else(|error| panic!("作れません: {error}"));

    let output = Command::new(env!("CARGO_BIN_EXE_paint"))
        .args(["serve", "--port", "0"])
        .current_dir(&dir)
        .output()
        .unwrap_or_else(|error| panic!("paint を起動できません: {error}"));
    let _ = fs::remove_dir_all(&dir);

    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
}

#[test]
fn api_project_は幅と高さと版と履歴と範囲を返す() {
    let served = Served::start_with_history("api-project");

    let reply = served.get("/api/project");
    let value = json_body(&reply);

    assert_eq!(reply.status, 200);
    assert!(
        reply
            .header("content-type")
            .is_some_and(|value| value.starts_with("application/json"))
    );
    assert_eq!(value["width"], 2);
    assert_eq!(value["height"], 2);
    assert!(value["project_revision"].as_u64().is_some_and(|n| n >= 4));
    let ids: Vec<&str> = value["checkpoints"]
        .as_array()
        .map(|list| list.iter().filter_map(|cp| cp["id"].as_str()).collect())
        .unwrap_or_default();
    assert_eq!(ids, ["cp-0001", "cp-0002"]);
    assert_eq!(value["checkpoints"][0]["name"], "赤");
    assert_eq!(value["checkpoints"][1]["width"], 2);
    assert_eq!(value["regions"][0]["id"], "r1");
    assert_eq!(value["regions"][0]["feather"], 0.0);
    assert_eq!(
        value["regions"][0]["polygon"],
        serde_json::json!([[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]])
    );
}

#[test]
fn api_image_はその時点の絵を_png_で返す() {
    let served = Served::start_with_history("api-image");

    let current = served.get("/api/image?cp=current");
    let first = served.get("/api/image?cp=cp-0001");
    let second = served.get("/api/image?cp=cp-0002");

    for reply in [&current, &first, &second] {
        assert_eq!(reply.status, 200);
        assert_eq!(reply.header("content-type"), Some("image/png"));
    }
    assert_eq!(png_pixels(&current.body), [0, 255, 0, 255].repeat(4));
    assert_eq!(png_pixels(&first.body), [255, 0, 0, 255].repeat(4));
    assert_eq!(png_pixels(&second.body), [0, 255, 0, 255].repeat(4));
}

#[test]
fn api_diff_は既存の_diff_の_json_を返し_パスは含めない() {
    let served = Served::start_with_history("api-diff");

    let reply = served.get("/api/diff?from=cp-0001&to=cp-0002");
    let value = json_body(&reply);

    assert_eq!(reply.status, 200);
    assert_eq!(value["from"]["checkpoint_id"], "cp-0001");
    assert_eq!(value["to"]["checkpoint_id"], "cp-0002");
    assert_eq!(value["changed_pixels"], 4);
    assert_eq!(
        value["bbox"],
        serde_json::json!({ "x": 0, "y": 0, "w": 2, "h": 2 })
    );
    assert_eq!(
        value["canvas"],
        serde_json::json!({ "width": 2, "height": 2 })
    );
    assert_eq!(value["size_changed"], false);
    assert!(value["max_channel_diff"]["r"].is_number());
    assert!(value.get("images").is_none());
    assert!(!reply.text().contains(".paint"));
}

#[test]
// .clone() は複製。revision は、JSON の値を持ち主のある値にして、あとの assert_eq! と比べるために取っておく。assert_ne! は「等しくない」の確かめ。[0, 0, 255, 255].repeat(4) は、青の 1 画素を 4 回並べる。
fn api_diff_は_current_を受け_paint_fill_の直後の絵と比べて版も新しくなる() {
    let served = Served::start_with_history("api-diff-current");
    run_paint(
        &served.dir,
        &["fill", "--region", "r1", "--color", "#0000ff"],
    );
    let revision = json_body(&served.get("/api/project"))["project_revision"].clone();

    let value = json_body(&served.get("/api/diff?from=cp-0002&to=current"));
    let after = served.get("/api/diff-image?from=cp-0002&to=current&kind=after");

    assert_eq!(value["from"]["checkpoint_id"], "cp-0002");
    assert_eq!(value["to"]["checkpoint_id"], "current");
    assert_eq!(value["to"]["project_revision"], revision);
    assert_eq!(value["project_revision"], revision);
    assert_eq!(value["changed_pixels"], 4);
    assert_eq!(
        value["bbox"],
        serde_json::json!({ "x": 0, "y": 0, "w": 2, "h": 2 })
    );
    assert_eq!(png_pixels(&after.body), [0, 0, 255, 255].repeat(4));
    run_paint(
        &served.dir,
        &["fill", "--region", "r1", "--color", "#ff00ff"],
    );
    let next = json_body(&served.get("/api/diff?from=cp-0002&to=current"));
    assert_ne!(next["to"]["project_revision"], revision);
    assert_ne!(next["to"]["blob"], value["to"]["blob"]);
}

#[test]
// serde_json::Value::Null は、JSON の null。差が無いとき bbox は null になる。
fn 現在どうしの比較は差が無く_存在しない_id_は_404のまま() {
    let served = Served::start_with_history("api-diff-current-same");

    let same = json_body(&served.get("/api/diff?from=current&to=current"));
    let missing = served.get("/api/diff?from=current&to=cp-9999");

    assert_eq!(same["changed_pixels"], 0);
    assert_eq!(same["bbox"], serde_json::Value::Null);
    assert_eq!(missing.status, 404);
}

#[test]
fn api_diff_image_は比較画像を_png_で返す() {
    let served = Served::start_with_history("api-diff-image");

    let before = served.get("/api/diff-image?from=cp-0001&to=cp-0002&kind=before");
    let after = served.get("/api/diff-image?from=cp-0001&to=cp-0002&kind=after");
    let absdiff = served.get("/api/diff-image?from=cp-0001&to=cp-0002&kind=absdiff");
    let bbox = served.get("/api/diff-image?from=cp-0001&to=cp-0002&kind=bbox");

    for reply in [&before, &after, &absdiff, &bbox] {
        assert_eq!(reply.status, 200);
        assert_eq!(reply.header("content-type"), Some("image/png"));
    }
    assert_eq!(png_pixels(&before.body), [255, 0, 0, 255].repeat(4));
    assert_eq!(png_pixels(&after.body), [0, 255, 0, 255].repeat(4));
}

#[test]
fn 存在しないチェックポイントは_404_で_json_のエラー() {
    let served = Served::start_with_history("api-404");
    let paths = [
        "/api/image?cp=cp-9999",
        "/api/diff?from=cp-0001&to=cp-9999",
        "/api/diff?from=cp-9999&to=cp-0001",
        "/api/diff-image?from=cp-0001&to=cp-9999&kind=before",
    ];

    for path in paths {
        let reply = served.get(path);

        assert_eq!(reply.status, 404, "{path}");
        assert_eq!(json_body(&reply)["error"]["kind"], "not_found", "{path}");
    }
}

#[test]
fn 引数が足りない_おかしい_api_は_400_で_json_のエラー() {
    let served = Served::start_with_history("api-400");
    let paths = [
        "/api/image",
        "/api/image?cp=",
        "/api/image?cp=../../etc/passwd",
        "/api/image?cp=cp-0001%2f..",
        "/api/diff?from=cp-0001",
        "/api/diff?to=cp-0001",
        "/api/diff-image?from=cp-0001&to=cp-0002",
        "/api/diff-image?from=cp-0001&to=cp-0002&kind=other",
        "/api/image?cp=cp-0001&cp=current",
    ];

    for path in paths {
        let reply = served.get(path);

        assert_eq!(reply.status, 400, "{path}");
        assert_eq!(
            json_body(&reply)["error"]["kind"],
            "invalid_input",
            "{path}"
        );
    }
}

#[test]
fn api_を何度呼んでも_フォルダの中は変わらず_diffs_も作らない() {
    let served = Served::start_with_history("api-readonly");
    let before = snapshot(&served.dir);

    for path in [
        "/api/project",
        "/api/image?cp=current",
        "/api/image?cp=cp-0001",
        "/api/diff?from=cp-0001&to=cp-0002",
        "/api/diff-image?from=cp-0001&to=cp-0002&kind=bbox",
        "/api/diff?from=cp-0001&to=current",
        "/api/diff-image?from=cp-0001&to=current&kind=bbox",
    ] {
        assert_eq!(served.get(path).status, 200, "{path}");
    }

    assert_eq!(snapshot(&served.dir), before);
    assert!(!served.dir.join(".paint/diffs").exists());
}

#[test]
fn api_にも_host_の検証と書き込みの拒否が効く() {
    let served = Served::start_with_history("api-guard");
    let port = served.port;

    let bad_host = served.get_with_host("/api/project", "evil.example");
    let post = served.raw(&format!(
        "POST /api/project HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 2\r\n\r\n{{}}"
    ));
    let delete = served.raw(&format!(
        "DELETE /api/image?cp=cp-0001 HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
    ));

    assert_eq!(bad_host.status, 403);
    assert_eq!(post.status, 405);
    assert_eq!(delete.status, 405);
}

#[test]
fn serve_中でも_paint_は書き込め_api_は新しい版を返す() {
    let served = Served::start_with_history("api-live");
    let before = json_body(&served.get("/api/project"))["project_revision"]
        .as_u64()
        .unwrap_or(0);

    run_paint(&served.dir, &["checkpoint", "あと"]);
    let after = json_body(&served.get("/api/project"));

    assert!(after["project_revision"].as_u64().unwrap_or(0) > before);
    assert_eq!(after["checkpoints"].as_array().map(Vec::len), Some(3));
}

#[test]
fn api_events_は接続したらいまの版を知らせ_変更のたびに新しい版を知らせる() {
    let served = Served::start_with_history("sse-notify");
    let revision = json_body(&served.get("/api/project"))["project_revision"]
        .as_u64()
        .unwrap_or(0);

    let mut events = EventStream::open(served.port, &format!("127.0.0.1:{}", served.port), "GET");
    let first = events.next(Duration::from_secs(10));
    run_paint(&served.dir, &["checkpoint", "あと"]);
    let second = events.next(Duration::from_secs(10));
    run_paint(&served.dir, &["checkpoint", "さらに"]);
    let third = events.next(Duration::from_secs(10));

    assert_eq!(events.status(), 200);
    assert!(
        events
            .reply_head
            .to_ascii_lowercase()
            .contains("content-type: text/event-stream")
    );
    assert_eq!(
        first,
        Some((
            "project".to_string(),
            serde_json::json!({ "project_revision": revision })
        ))
    );
    assert_eq!(
        second,
        Some((
            "project".to_string(),
            serde_json::json!({ "project_revision": revision + 1 })
        ))
    );
    assert_eq!(
        third,
        Some((
            "project".to_string(),
            serde_json::json!({ "project_revision": revision + 2 })
        ))
    );
}

#[test]
fn 変更が無い間は_イベントを送らない() {
    let served = Served::start_with_history("sse-quiet");
    let mut events = EventStream::open(served.port, &format!("127.0.0.1:{}", served.port), "GET");
    let first = events.next(Duration::from_secs(10));

    let quiet = events.next(Duration::from_millis(800));

    assert!(first.is_some());
    assert_eq!(quiet, None);
}

#[test]
fn api_events_にも_host_の検証と_cors_なしと書き込みの拒否が効く() {
    let served = Served::start_with_history("sse-guard");
    let port = served.port;

    let bad_host = EventStream::open(port, "evil.example", "GET");
    let post = EventStream::open(port, &format!("127.0.0.1:{port}"), "POST");
    let ok = EventStream::open(port, &format!("127.0.0.1:{port}"), "GET");

    assert_eq!(bad_host.status(), 403);
    assert_eq!(post.status(), 405);
    assert!(
        !ok.reply_head
            .to_ascii_lowercase()
            .contains("access-control-")
    );
    assert!(ok.reply_head.contains("Content-Security-Policy"));
}

#[test]
fn head_は_events_を開かず見出しだけで終わる() {
    let served = Served::start_with_history("sse-head");
    let mut head = EventStream::open(served.port, &format!("127.0.0.1:{}", served.port), "HEAD");

    let next = head.next(Duration::from_secs(5));

    assert_eq!(head.status(), 200);
    assert_eq!(next, None);
}

#[test]
fn events_の接続は上限があり_切断すると枠が空いてまた開ける() {
    let served = Served::start_with_history("sse-limit");
    let host = format!("127.0.0.1:{}", served.port);
    let mut open: Vec<EventStream> = (0..8)
        .map(|_| EventStream::open(served.port, &host, "GET"))
        .collect();
    for events in &mut open {
        assert!(events.next(Duration::from_secs(10)).is_some());
    }

    let over = EventStream::open(served.port, &host, "GET");
    let normal = served.get("/api/project");
    drop(open);
    let mut again_status = 0;
    for _ in 0..50 {
        again_status = EventStream::open(served.port, &host, "GET").status();
        if again_status == 200 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    assert_eq!(over.status(), 503);
    assert_eq!(normal.status, 200);
    assert_eq!(again_status, 200);
}

#[test]
fn events_を開いたままでも_通常の_api_は答え_paint_は書き込める() {
    let served = Served::start_with_history("sse-parallel");
    let mut events = EventStream::open(served.port, &format!("127.0.0.1:{}", served.port), "GET");
    let _ = events.next(Duration::from_secs(10));

    run_paint(&served.dir, &["checkpoint", "並行"]);
    let project = served.get("/api/project");

    assert_eq!(project.status, 200);
    assert_eq!(
        json_body(&project)["checkpoints"].as_array().map(Vec::len),
        Some(3)
    );
}

// 画面の HTML から、script と link が指すファイルの道（/assets/…）を取り出す。
// split(文字) は、その文字で区切る。skip(1) は、最初の 1 つ（区切りの前）を飛ばす。split('"').next() は、次の " の前まで。unwrap_or("") は、無ければ空の文字。
fn asset_paths(html: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for marker in ["src=\"", "href=\""] {
        for part in html.split(marker).skip(1) {
            let path = part.split('"').next().unwrap_or("");
            if path.starts_with("/assets/") {
                paths.push(path.to_string());
            }
        }
    }

    paths
}

#[test]
fn ルートは埋め込んだ画面の_html_を返し_インラインのスクリプトとスタイルを含まない() {
    let served = Served::start("screen", &[]);

    let reply = served.get("/");
    let text = reply.text();

    assert_eq!(reply.status, 200);
    assert!(
        reply
            .header("content-type")
            .is_some_and(|value| value.starts_with("text/html"))
    );
    assert!(text.contains("<div id=\"root\">"), "{text}");
    assert!(text.contains("<script type=\"module\""), "{text}");
    assert!(
        !text.contains("<style") && !text.contains(" style="),
        "{text}"
    );
    // <script ごとに区切り、> までの 1 つのタグを見る。skip(1) で、最初（<script の前）を飛ばす。
    for part in text.split("<script").skip(1) {
        let tag = part.split('>').next().unwrap_or("");

        assert!(
            tag.contains(" src=\"/assets/"),
            "src の無い script があります: {tag}"
        );
    }
    assert!(
        !text.contains("http://") && !text.contains("https://"),
        "{text}"
    );
}

#[test]
fn 画面が読むファイルは_種類ごとの_content_type_で返り_キャッシュさせない() {
    let served = Served::start("assets", &[]);
    let paths = asset_paths(&served.get("/").text());

    assert!(paths.iter().any(|path| path.ends_with(".js")), "{paths:?}");
    assert!(paths.iter().any(|path| path.ends_with(".css")), "{paths:?}");
    for path in paths {
        let reply = served.get(&path);
        let expected = if path.ends_with(".js") {
            "text/javascript"
        } else {
            "text/css"
        };

        assert_eq!(reply.status, 200, "{path}");
        assert!(
            reply
                .header("content-type")
                .is_some_and(|value| value.starts_with(expected)),
            "{path}"
        );
        assert_eq!(reply.header("cache-control"), Some("no-store"), "{path}");
        assert_eq!(
            reply.header("x-content-type-options"),
            Some("nosniff"),
            "{path}"
        );
        assert!(
            reply
                .header("content-security-policy")
                .is_some_and(|value| value.contains("default-src 'self'")),
            "{path}"
        );
        assert!(!reply.body.is_empty(), "{path}");
    }
}

#[test]
fn 未知の道とさかのぼる道は_index_html_に落とさず_404_の_json() {
    let served = Served::start("unknown", &[]);

    for path in [
        "/nothing",
        "/assets/missing.js",
        "/spa/route",
        "/../Cargo.toml",
        "/assets/../index.html",
        "/%2e%2e/%2e%2e/etc/passwd",
        "/assets/%2e%2e/index.html",
    ] {
        let reply = served.get(path);
        let value: serde_json::Value = serde_json::from_slice(&reply.body)
            .unwrap_or_else(|error| panic!("{path}: JSON ではありません: {error}"));

        assert_eq!(reply.status, 404, "{path}");
        assert_eq!(value["error"]["kind"], "not_found", "{path}");
    }
}

// 1 つの読み取りの結果が、壊れていないかを調べる。壊れていれば理由を返す。絵は全面が単色（赤・緑・青のどれか）で、半端に書き換わった画像は混ざらない。
// &mut u64 は、書き換えてよい借り方（前に見た版を覚えておく）。Option<String> は、壊れていれば Some(理由)、問題なしなら None。? は Option でも使え、None ならその場で None を返す。let Some(x) = 式 else { ... } は、式が Some のときだけ x に取り出し、None なら else の中（ここでは Some(理由) を返して終わる）。as_u64() は、数でなければ None。pixels.get(..4) は、最初の 4 バイト（1 画素）で、足りなければ None。どちらも、読めないときは「壊れている」と返す。chunks(4) は 4 バイトずつに区切り、all(|pixel| pixel == first) は、全部の画素が最初と同じ（全面が単色）か。older.then(|| ...) は、older が真のときだけ Some(...) を作る（bool の then）。
fn broken_reason(path: &str, reply: &Reply, last_revision: &mut u64) -> Option<String> {
    if reply.status != 200 {
        return Some(format!("{path}: 状態 {}（{}）", reply.status, reply.text()));
    }
    if path.starts_with("/api/project") {
        let Some(revision) = json_body(reply)["project_revision"].as_u64() else {
            return Some(format!("{path}: 版が数ではありません"));
        };
        let older = revision < *last_revision;
        *last_revision = revision;
        return older.then(|| format!("{path}: 版が戻りました（{revision}）"));
    }
    let pixels = png_pixels(&reply.body);
    let Some(first) = pixels.get(..4) else {
        return Some(format!(
            "{path}: 画素が足りません（{} バイト）",
            pixels.len()
        ));
    };
    let solid = pixels.chunks(4).all(|pixel| pixel == first);
    let known = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]
        .iter()
        .any(|color| color == first);

    (path.starts_with("/api/image") && !(solid && known))
        .then(|| format!("{path}: 半端な画素が混ざっています"))
}

// 1 つの小さな PNG の本文を作る。color は画素の並び（RGBA か灰色）。
// png::Encoder::new(&mut out, 1, 1) は、out（バイト列）に 1×1 の PNG を書く入れ物。&mut は書き換えてよい借り方。drop(writer) は、writer を捨てて書き終える（out の借りを返す）。png::ColorType と BitDepth は、画素の並びと 1 色あたりのビット数。
fn png_bytes(color: png::ColorType, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 1, 1);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .unwrap_or_else(|error| panic!("ヘッダを書けません: {error}"));
    writer
        .write_image_data(data)
        .unwrap_or_else(|error| panic!("画素を書けません: {error}"));
    drop(writer);

    out
}

// 偽の返事（状態 200）を作る。headers: Vec::new() は、中身が空の並び。
fn ok_reply(body: Vec<u8>) -> Reply {
    Reply {
        body,
        headers: Vec::new(),
        status: 200,
    }
}

// br#"..."# は、バイト列の生の文字列（中の " をそのまま書ける）。.to_vec() は、借りたバイト列から Vec<u8> を作る。is_some() は Some か。{reason:?} は、中身をデバッグの形で埋め込む。
#[test]
fn 版が数でない_project_の返事は_壊れていると判定する() {
    let reply = ok_reply(br#"{"project_revision":"5"}"#.to_vec());
    let mut last = 0;

    let reason = broken_reason("/api/project", &reply, &mut last);

    assert!(reason.is_some(), "数でない版が通った: {reason:?}");
}

#[test]
fn 画素が_1_つに満たない絵は_壊れていると判定する() {
    let reply = ok_reply(png_bytes(png::ColorType::Grayscale, &[7]));
    let mut last = 0;

    let reason = broken_reason("/api/image?cp=current", &reply, &mut last);

    assert!(reason.is_some(), "画素が足りない絵が通った: {reason:?}");
}

// assert_eq!(a, b) は a と b が等しいか。None と比べるので、Option<String> が PartialEq を持つことを使う。
#[test]
fn 正しい返事は_壊れていると判定しない() {
    let red = ok_reply(png_bytes(png::ColorType::Rgba, &[255, 0, 0, 255]));
    let project = ok_reply(br#"{"project_revision":3}"#.to_vec());
    let mut last = 2;

    assert_eq!(
        broken_reason("/api/image?cp=current", &red, &mut last),
        None
    );
    assert_eq!(broken_reason("/api/project", &project, &mut last), None);
    assert_eq!(last, 3);
}

// stop が立つまで、path を読み続ける。数と、壊れていた理由を返す。
// &AtomicBool は、複数のスレッドで安全に読み書きできる真偽の値（借りる）。stop.load(Ordering::Relaxed) は、いまの値を読む。while は、条件が真の間くり返す。problems.extend(Option) は、Some のときだけ足す。
fn read_until_stopped(served: &Served, path: &str, stop: &AtomicBool) -> (usize, Vec<String>) {
    let mut count = 0;
    let mut problems = Vec::new();
    let mut last_revision = 0;

    while !stop.load(Ordering::Relaxed) {
        let reply = served.get(path);
        problems.extend(broken_reason(path, &reply, &mut last_revision));
        count += 1;
    }

    (count, problems)
}

#[test]
// std::thread::scope(|scope| { ... }) は、中で作ったスレッドが全部終わるまで待つ書き方。借りた値（served と stop）を、スレッドに渡せる。scope.spawn(|| ...) は、スレッドを 1 つ起こし、join() で終わりを待って結果を受け取る。
// ここでは、3 本のスレッドが絵（/api/image）・比較画像（/api/diff-image）・/api/project を読み続け、その間に本流で paint fill を 30 回打つ。status.code() は終了コード（Option<i32>）。全部 Some(0)（成功）で、4（競合）が 1 つも無いことを確かめる。reads.iter().zip(paths) は、結果と道を組にして順に回す。
fn 重い読み取りを続けても_paint_fill_は終了コード_4_にならず_読み取りも壊れない() {
    let served = Served::start_sized("lock-free", LARGE);
    let stop = AtomicBool::new(false);
    let paths = [
        "/api/image?cp=current",
        "/api/diff-image?from=cp-0001&to=cp-0002&kind=absdiff",
        "/api/project",
    ];
    let mut codes = Vec::new();

    let reads = std::thread::scope(|scope| {
        let readers: Vec<_> = paths
            .iter()
            .map(|path| scope.spawn(|| read_until_stopped(&served, path, &stop)))
            .collect();
        for round in 0..30 {
            let color = ["#00ff00", "#0000ff", "#ff0000"][round % 3];
            let status = Command::new(env!("CARGO_BIN_EXE_paint"))
                .args(["fill", "--region", "r1", "--color", color])
                .current_dir(&served.dir)
                .output()
                .unwrap_or_else(|error| panic!("paint を起動できません: {error}"))
                .status;
            codes.push(status.code());
        }
        stop.store(true, Ordering::Relaxed);

        readers
            .into_iter()
            .map(|reader| {
                reader
                    .join()
                    .unwrap_or_else(|_| panic!("読み手が落ちました"))
            })
            .collect::<Vec<_>>()
    });

    assert!(
        codes.iter().all(|code| *code == Some(0)),
        "fill の終了コード: {codes:?}"
    );
    for ((count, problems), path) in reads.iter().zip(paths) {
        assert!(problems.is_empty(), "{path}: {problems:?}");
        assert!(
            *count >= 5,
            "{path}: 読み取りが {count} 回しか重ならなかった"
        );
    }
}
