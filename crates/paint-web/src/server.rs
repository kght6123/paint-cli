// 待ち受け。127.0.0.1 の 1 か所だけ（--host は無い）。接続ごとに 1 スレッドで、同時の接続の数に上限を置く。
use crate::guard::Guard;
use crate::http::{ReadFailure, Request, Response, finish, read_request, write_response};
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

// 同時に処理する接続の上限。超えたら、新しい接続にはすぐ 503 を返して閉じる。
const MAX_CONNECTIONS: usize = 64;
// リクエストの見出しを読み終えるまでの時間の上限（遅い相手でスレッドを使い切られないため）と、1 回の読み書きの待ち時間。
const HEAD_DEADLINE: Duration = Duration::from_secs(10);
const IO_TIMEOUT: Duration = Duration::from_secs(5);

// 道に合う返事を作る関数。待ち受けの側（paint-cli）が、読み取りのユースケースにつないで渡す。
pub type Handler = Arc<dyn Fn(&Request) -> Response + Send + Sync>;

// 起動の設定。port が 0 なら、OS が空いているポートを選ぶ。
pub struct Config {
    pub allow_hosts: Vec<String>,
    pub port: u16,
}

// 待ち受けているサーバー。bind でポートを開き、run で受け付けを始める。
pub struct Server {
    addr: SocketAddr,
    guard: Arc<Guard>,
    handler: Handler,
    listener: TcpListener,
    shared: Arc<Shared>,
}

// 止める道具。別のスレッドから、run を終わらせる（テストで使う）。
pub struct Stopper {
    addr: SocketAddr,
    shared: Arc<Shared>,
}

// 全部の接続で共有する値。active は処理中の接続の数、stopped は止める指示。
struct Shared {
    active: AtomicUsize,
    stopped: AtomicBool,
}

// 接続 1 つ分の枠。持っている間だけ active に数えられ、スレッドが終わる（パニックでも）と自動で空く。
struct Slot {
    shared: Arc<Shared>,
}

impl Server {
    /// 127.0.0.1 のポートを開く。Host の許可一覧は、実際に開いたポートで作る。
    /// # Errors
    /// ポートが使われているなど、開けないとき。
    pub fn bind(config: &Config, handler: Handler) -> io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, config.port)))?;
        let addr = listener.local_addr()?;

        Ok(Self {
            addr,
            guard: Arc::new(Guard::new(addr.port(), &config.allow_hosts)),
            handler,
            listener,
            shared: Arc::new(Shared {
                active: AtomicUsize::new(0),
                stopped: AtomicBool::new(false),
            }),
        })
    }

    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    // 受け付けを続ける。止める指示が来るまで戻らない。
    pub fn run(&self) {
        for stream in self.listener.incoming() {
            if self.shared.stopped.load(Ordering::Acquire) {
                break;
            }
            if let Ok(stream) = stream {
                self.dispatch(stream);
            }
        }
    }

    #[must_use]
    pub fn stopper(&self) -> Stopper {
        Stopper {
            addr: self.addr,
            shared: Arc::clone(&self.shared),
        }
    }

    // 枠が空いていれば接続ごとのスレッドで処理し、満杯なら 503 を返して閉じる。
    fn dispatch(&self, stream: TcpStream) {
        let Some(slot) = Slot::take(&self.shared) else {
            reject_busy(stream);
            return;
        };
        let guard = Arc::clone(&self.guard);
        let handler = Arc::clone(&self.handler);

        // スレッドを作れなかったら、stream も slot も捨てられる（接続は閉じ、枠は空く）。
        let _ = thread::Builder::new()
            .name("paint-serve-connection".to_string())
            .spawn(move || {
                let _slot = slot;
                serve_connection(stream, &guard, &handler);
            });
    }
}

impl Stopper {
    // 止める指示を出し、待っている受け付けを 1 回の接続で起こす。
    pub fn stop(&self) {
        self.shared.stopped.store(true, Ordering::Release);
        wake(self.addr);
    }
}

impl Slot {
    // 枠を 1 つ取る。上限なら None。
    fn take(shared: &Arc<Shared>) -> Option<Self> {
        let before = shared.active.fetch_add(1, Ordering::AcqRel);
        if before >= MAX_CONNECTIONS {
            shared.active.fetch_sub(1, Ordering::AcqRel);
            return None;
        }

        Some(Self {
            shared: Arc::clone(shared),
        })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.shared.active.fetch_sub(1, Ordering::AcqRel);
    }
}

// 受け付けを 1 回の接続で起こす（つながるかどうかは問わない）。
fn wake(addr: SocketAddr) {
    let _ = TcpStream::connect(addr);
}

// 満杯のときの返事。受け付けのスレッドを止めないよう、書く時間は短くする。
fn reject_busy(mut stream: TcpStream) {
    let response = Response::error(503, "busy", "接続が多すぎます。少し待ってからもう一度");
    let timeout = stream.set_write_timeout(Some(Duration::from_secs(1)));
    if timeout.is_ok() && write_response(&mut stream, &response, false).is_ok() {
        finish(&mut stream);
    }
}

// 1 つの接続を処理する。リクエストを読む → 入口の検査 → 道の返事 → 書く、の順。
fn serve_connection(mut stream: TcpStream, guard: &Guard, handler: &Handler) {
    let timeouts = stream
        .set_read_timeout(Some(IO_TIMEOUT))
        .and_then(|()| stream.set_write_timeout(Some(IO_TIMEOUT)));
    if timeouts.is_err() {
        return;
    }
    let (response, head_only) = match read_request(&mut stream, Instant::now() + HEAD_DEADLINE) {
        Ok(request) => (answer(&request, guard, handler), request.method == "HEAD"),
        Err(ReadFailure::Closed) => return,
        Err(ReadFailure::Malformed) => (
            Response::error(400, "bad_request", "HTTP のリクエストとして読めません"),
            false,
        ),
        Err(ReadFailure::TooLarge) => (
            Response::error(431, "header_too_large", "見出しが大きすぎます"),
            false,
        ),
    };

    if write_response(&mut stream, &response, head_only).is_ok() {
        finish(&mut stream);
    }
}

// 入口の検査を通ったものだけ、道の返事を作る。
fn answer(request: &Request, guard: &Guard, handler: &Handler) -> Response {
    guard.check(request).unwrap_or_else(|| handler(request))
}

#[cfg(test)]
mod tests {
    use super::{Config, Handler, MAX_CONNECTIONS, Server, Stopper};
    use crate::http::{Request, Response};
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    // 待ち受けを別のスレッドで動かす。止めるときは stop。
    struct Running {
        join: Option<JoinHandle<()>>,
        port: u16,
        stopper: Stopper,
    }

    impl Running {
        fn start(allow_hosts: &[&str]) -> Self {
            let handler: Handler =
                Arc::new(|request: &Request| Response::html(&format!("path={}", request.path)));
            let server = Server::bind(
                &Config {
                    allow_hosts: allow_hosts.iter().map(ToString::to_string).collect(),
                    port: 0,
                },
                handler,
            )
            .expect("開けるはず");
            let (port, stopper) = (server.addr().port(), server.stopper());
            let join = thread::spawn(move || server.run());

            Self {
                join: Some(join),
                port,
                stopper,
            }
        }

        fn send(&self, text: &str) -> String {
            let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("つながるはず");
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .expect("決められるはず");
            stream.write_all(text.as_bytes()).expect("送れるはず");
            let mut reply = String::new();
            let _ = stream.read_to_string(&mut reply);

            reply
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            self.stopper.stop();
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    #[test]
    fn 許可した_host_の_get_に答える() {
        let running = Running::start(&[]);

        let reply = running.send(&format!(
            "GET /x HTTP/1.1\r\nHost: localhost:{}\r\n\r\n",
            running.port
        ));

        assert!(reply.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(reply.ends_with("path=/x"));
    }

    #[test]
    fn 待ち受けのアドレスは_127_0_0_1_に固定されている() {
        let handler: Handler = Arc::new(|_: &Request| Response::html(""));
        let server = Server::bind(
            &Config {
                allow_hosts: Vec::new(),
                port: 0,
            },
            handler,
        )
        .expect("開けるはず");

        assert!(server.addr().ip().is_loopback());
        assert_eq!(server.addr().ip().to_string(), "127.0.0.1");
    }

    #[test]
    fn 許可しない_host_と_書き込みのメソッドには_道の返事を作らない() {
        let running = Running::start(&[]);
        let port = running.port;

        let bad_host = running.send("GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n");
        let post = running.send(&format!(
            "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 1\r\n\r\nx"
        ));

        assert!(bad_host.starts_with("HTTP/1.1 403 Forbidden\r\n"));
        assert!(post.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"));
        assert!(!bad_host.contains("path=") && !post.contains("path="));
    }

    #[test]
    fn 接続の上限を超えたら_503_で閉じ_空いたらまた受け付ける() {
        let running = Running::start(&[]);
        let idle: Vec<TcpStream> = (0..MAX_CONNECTIONS)
            .map(|_| TcpStream::connect(("127.0.0.1", running.port)).expect("つながるはず"))
            .collect();
        let request = format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", running.port);

        // 何も送らない接続が枠を持ったままなので、次の接続は 503（受け付けのスレッドが数えるまで少し待つ）。
        let mut busy = String::new();
        let start = Instant::now();
        while !busy.starts_with("HTTP/1.1 503") && start.elapsed() < Duration::from_secs(5) {
            busy = running.send(&request);
        }
        drop(idle);
        let mut again = String::new();
        let start = Instant::now();
        while !again.starts_with("HTTP/1.1 200") && start.elapsed() < Duration::from_secs(5) {
            again = running.send(&request);
        }

        assert!(busy.starts_with("HTTP/1.1 503 Service Unavailable\r\n"));
        assert!(again.starts_with("HTTP/1.1 200 OK\r\n"));
    }
}
