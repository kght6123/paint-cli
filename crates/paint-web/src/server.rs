// 待ち受け。127.0.0.1 の 1 か所だけ（--host は無い）。接続ごとに 1 スレッドで、同時の接続の数に上限を置く。
use crate::guard::Guard;
use crate::http::{
    ReadFailure, Request, Response, Stream, finish, finish_now, read_request, write_response,
};
use std::io;
// Ipv4Addr は IPv4 のアドレス（127.0.0.1 など）、SocketAddr は「アドレス + ポート」、TcpListener は、接続を待ち受ける道具。
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
// Arc は、1 つの値を複数のスレッドで持ち合う入れ物（持ち主の数を数えて、最後の 1 人が手放したら片付ける）。複製（clone）しても、中身は複製せず、数が 1 増えるだけ。
use std::sync::Arc;
// Atomic は、複数のスレッドから同時に足したり変えたりしても、数がずれない値。Ordering は、その操作の順番の約束（Acquire / Release / AcqRel は、他のスレッドから見える順番をそろえる）。
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
// thread は、スレッド（同時に動く処理）を作る部品。
use std::thread;
use std::time::{Duration, Instant};

// 同時に処理する接続の上限。超えたら、新しい接続にはすぐ 503 を返して閉じる。
const MAX_CONNECTIONS: usize = 64;
// 同時に開いておける SSE（イベントの流れ）の上限。1 つが 1 スレッドを長く使うので、普通の接続より少なくする。超えたら 503。
// pub const は、外にも見せる定数（events.rs のテストが使う）。
pub const MAX_STREAMS: usize = 8;
// リクエストの見出しを読み終えるまでの時間の上限（遅い相手でスレッドを使い切られないため）と、1 回の読み書きの待ち時間。
const HEAD_DEADLINE: Duration = Duration::from_secs(10);
const IO_TIMEOUT: Duration = Duration::from_secs(5);

// 道に合う返事を作る関数。待ち受けの側（paint-cli）が、読み取りのユースケースにつないで渡す。
// type 名前 = 型; は、型の別名。dyn Fn(&Request) -> Response は、「Request を借りて Response を返す関数なら何でも」（dyn は、中身の型を実行時に決める印）。+ Send + Sync は、スレッドの間で渡せて、同時に呼べるという約束。Arc で包むので、接続ごとのスレッドで持ち合える。
pub type Handler = Arc<dyn Fn(&Request) -> Response + Send + Sync>;

// 起動の設定。port が 0 なら、OS が空いているポートを選ぶ。
// Vec<String> は、文字の並び。ここの値は、paint-cli が引数から作って渡す。
pub struct Config {
    pub allow_hosts: Vec<String>,
    pub port: u16,
}

// 待ち受けているサーバー。bind でポートを開き、run で受け付けを始める。
// Arc<Guard> は、Guard を複数のスレッドで持ち合う。TcpListener は、ポートを開いたままの待ち受け。
pub struct Server {
    addr: SocketAddr,
    guard: Arc<Guard>,
    handler: Handler,
    listener: TcpListener,
    shared: Arc<Shared>,
}

// 止める道具。別のスレッドから、run を終わらせる（テストで使う）。
// 別のスレッドから run を終わらせるための道具。addr は、起こすためにつなぐ先。
pub struct Stopper {
    addr: SocketAddr,
    shared: Arc<Shared>,
}

// 全部の接続で共有する値。active は処理中の接続の数、stopped は止める指示。
// AtomicUsize は、スレッドの間で安全に足し引きできる整数。AtomicBool は、同じ形の true / false。
struct Shared {
    active: AtomicUsize,
    stopped: AtomicBool,
    // SSE（イベントの流れ）を開いている数。普通の接続の数（active）とは別に数える。
    streams: AtomicUsize,
}

// 接続 1 つ分の枠。持っている間だけ active に数えられ、スレッドが終わる（パニックでも）と自動で空く。
// スレッドが終わると Slot が捨てられ、下の Drop で数が戻る。「枠を取ったら必ず返す」を、書き忘れなくす形（RAII）。
struct Slot {
    shared: Arc<Shared>,
    // true なら SSE の枠、false なら普通の接続の枠。
    stream: bool,
}

// Server のメソッドを足す。
impl Server {
    /// 127.0.0.1 のポートを開く。Host の許可一覧は、実際に開いたポートで作る。
    /// # Errors
    /// ポートが使われているなど、開けないとき。
    // io::Result<Self> は、成功なら Server、失敗なら入出力の失敗。Self は Server のこと。ポートが使われているときなどに失敗する。
    pub fn bind(config: &Config, handler: Handler) -> io::Result<Self> {
        // TcpListener::bind(アドレス) は、そのアドレスで待ち受けを始める。SocketAddr::from((Ipv4Addr::LOCALHOST, ポート)) は、127.0.0.1 とポートの組から作る（LOCALHOST は 127.0.0.1 の定数）。0.0.0.0 ではなく LOCALHOST だけを書いているので、LAN には開かない。
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, config.port)))?;
        // local_addr() は、実際に開いたアドレス。ポートに 0 を頼んだときは、OS が選んだ番号がここに入る。
        let addr = listener.local_addr()?;

        Ok(Self {
            addr,
            // Arc::new(値) は、値を Arc に入れる。
            guard: Arc::new(Guard::new(addr.port(), &config.allow_hosts)),
            handler,
            listener,
            shared: Arc::new(Shared {
                // new(0) で、最初の値を 0 にする。
                active: AtomicUsize::new(0),
                stopped: AtomicBool::new(false),
                streams: AtomicUsize::new(0),
            }),
        })
    }

    #[must_use]
    // SocketAddr は Copy（コピーしても元と同じ）なので、借りずに値を返せる。
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    // 受け付けを続ける。止める指示が来るまで戻らない。
    // for stream in self.listener.incoming() は、接続が来るたびに 1 つずつ取り出して繰り返す（来るまで待つ）。取り出す値は Result。
    pub fn run(&self) {
        for stream in self.listener.incoming() {
            // load は、原子の値を読む。止める指示が来ていれば、for を break で抜ける。
            if self.shared.stopped.load(Ordering::Acquire) {
                break;
            }
            // Ok のときだけ（つながったときだけ）、中の接続を取り出す。同じ名前 stream で作り直す（let の作り直し）。
            if let Ok(stream) = stream {
                self.dispatch(stream);
            }
        }
    }

    #[must_use]
    // Arc::clone(&self.shared) は、中身を複製せず、持ち主を 1 人増やす。
    pub fn stopper(&self) -> Stopper {
        Stopper {
            addr: self.addr,
            shared: Arc::clone(&self.shared),
        }
    }

    // 枠が空いていれば接続ごとのスレッドで処理し、満杯なら 503 を返して閉じる。
    // 1 つの接続を、枠が空いていればスレッドで処理し、満杯なら断る。
    fn dispatch(&self, stream: TcpStream) {
        // let 形 = 値 else { } は、形が合わなければ else に進む（else では必ず抜ける）。枠が取れなければ（None）、503 を返して return。
        let Some(slot) = Slot::take(&self.shared, false) else {
            reject_busy(stream);
            return;
        };
        // スレッドの中に持ち込むために、持ち主を増やす（clone）。
        let guard = Arc::clone(&self.guard);
        let handler = Arc::clone(&self.handler);
        let shared = Arc::clone(&self.shared);

        // スレッドを作れなかったら、stream も slot も捨てられる（接続は閉じ、枠は空く）。
        // thread::Builder は、名前などを決めてスレッドを作る。spawn(move || { ... }) は、クロージャをスレッドで動かす。move は、外の変数（stream・slot など）の持ち主を、クロージャの中に移す印。spawn は Result を返し、作れなかったときは、移した値が捨てられて接続は閉じ、枠も戻る。let _ = は、その結果を使わずに捨てる。
        let _ = thread::Builder::new()
            .name("paint-serve-connection".to_string())
            .spawn(move || {
                // 先頭が _ の名前は「使わない」印。ただ、持っている間は枠が数えられ、スレッドが終わって捨てられるときに Drop で戻る。
                let _slot = slot;
                serve_connection(stream, &guard, &handler, &shared);
            });
    }
}

// Stopper のメソッドを足す。
impl Stopper {
    // 止める指示を出し、待っている受け付けを 1 回の接続で起こす。
    // store(true, Release) は、原子の値を書く。そのあと wake で、待っている受け付けを 1 回の接続で起こす（受け付けは、接続が来ないと止める指示に気づけないため）。
    pub fn stop(&self) {
        self.shared.stopped.store(true, Ordering::Release);
        wake(self.addr);
    }
}

// Slot のメソッドを足す。
impl Slot {
    // 枠を 1 つ取る。上限なら None。
    // fetch_add(1, AcqRel) は、原子の値に 1 足して、足す前の値を返す。上限以上なら fetch_sub で戻して None を返す。Some(Self { ... }) は、枠が取れたこと。
    // then_some(値) は、条件が true のとき Some(値)、false のとき None にする。上限を超えたときは、slot が捨てられて、Drop で数が戻る。
    fn take(shared: &Arc<Shared>, stream: bool) -> Option<Self> {
        let slot = Self {
            shared: Arc::clone(shared),
            stream,
        };
        let before = slot.counter().fetch_add(1, Ordering::AcqRel);
        // 上限のときは、この slot を捨てる（Drop が数を戻す）。
        (before < slot.limit()).then_some(slot)
    }

    // 数えている場所（普通の接続か、SSE か）。
    // 枠の種類で、数える場所を選ぶ。戻り値の &AtomicUsize は、借りた原子の整数。if を式として使う。
    fn counter(&self) -> &AtomicUsize {
        if self.stream {
            &self.shared.streams
        } else {
            &self.shared.active
        }
    }

    // 枠の種類で、上限を選ぶ。
    fn limit(&self) -> usize {
        if self.stream {
            MAX_STREAMS
        } else {
            MAX_CONNECTIONS
        }
    }
}

// Drop は、値が捨てられるときに自動で動く約束。fetch_sub(1, ...) で、数を 1 戻す。
impl Drop for Slot {
    fn drop(&mut self) {
        self.counter().fetch_sub(1, Ordering::AcqRel);
    }
}

// 受け付けを 1 回の接続で起こす（つながるかどうかは問わない）。
// TcpStream::connect(アドレス) は、つなぐ。結果は使わない（受け付けを起こせればよい）。
fn wake(addr: SocketAddr) {
    let _ = TcpStream::connect(addr);
}

// 満杯のときの返事。受け付けのスレッドを止めないよう、書く時間は短くする。
// mut stream: TcpStream は、持ち主ごと受け取り、中身を変える（書く）。関数の最後で捨てられ、接続が閉じる。
// finish_now は、待たない後始末（http.rs）。受け付けのスレッドは、503 を書いたら、相手が閉じるのを待たずに戻る。
fn reject_busy(mut stream: TcpStream) {
    let response = Response::error(503, "busy", "接続が多すぎます。少し待ってからもう一度");
    // set_write_timeout は、書く待ち時間を決める。1 秒で書けなければ、受け付けのスレッドを止めずに諦める。
    let timeout = stream.set_write_timeout(Some(Duration::from_secs(1)));
    if timeout.is_ok() && write_response(&mut stream, &response, false).is_ok() {
        finish_now(&mut stream);
    }
}

// 1 つの接続を処理する。リクエストを読む → 入口の検査 → 道の返事 → 書く、の順。
// guard: &Guard と handler: &Handler は、スレッドで持ち合っている値を借りる。
fn serve_connection(mut stream: TcpStream, guard: &Guard, handler: &Handler, shared: &Arc<Shared>) {
    // and_then(|()| ...) は、前が成功のときだけ次を動かす。|()| は、何も受け取らないクロージャ。読む待ち時間と書く待ち時間を、どちらも決める。
    let timeouts = stream
        .set_read_timeout(Some(IO_TIMEOUT))
        .and_then(|()| stream.set_write_timeout(Some(IO_TIMEOUT)));
    if timeouts.is_err() {
        return;
    }
    // match の結果を、(返事, HEAD か) のタプルにして受け取る。Err(ReadFailure::Closed) => return は、相手が切れていたので何も返さずに終える。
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

    // mut は、あとで中身を変える変数。run_follow が、response の follow を取り出して動かす。
    let (mut response, slot) = admit(response, head_only, shared);

    if write_response(&mut stream, &response, head_only).is_ok() {
        run_follow(&mut response, slot, &mut stream, shared);
        finish(&mut stream);
    }
}

// イベントの流れ（follow）を持つ返事を、流してよいか決める。HEAD は流さない（見出しだけ）。SSE の枠が満杯なら、503 に替える。流すときは、その枠を返す。
// 返事に follow があるときだけ、流してよいかを決める。(Response, Option<Slot>) は、返す返事と、取れた枠の組。HEAD は、follow を None にして、見出しだけで終える。
fn admit(
    mut response: Response,
    head_only: bool,
    shared: &Arc<Shared>,
) -> (Response, Option<Slot>) {
    if response.follow.is_none() {
        return (response, None);
    }
    if head_only {
        response.follow = None;
        return (response, None);
    }

    // SSE の枠が取れれば Some(slot)、満杯なら None。満杯のときは、返事を 503 の JSON に替える。
    match Slot::take(shared, true) {
        Some(slot) => (response, Some(slot)),
        None => (
            Response::error(503, "busy_streams", "イベントの接続が多すぎます"),
            None,
        ),
    }
}

// 返事の見出しを書いたあと、イベントの流れを動かす。接続が切れるか、サーバーが止められるまで戻らない。枠は、流れが終わるまで持つ。
// if let (Some(follow), Some(_slot)) = (response.follow.take(), slot) は、2 つの値の組が両方 Some のときだけ動く。take() は、Option の中身を取り出して、元を None にする。_slot は、使わないが、このブロックの終わりまで持ち、終わりに捨てて枠を返す（名前を付けているので、すぐには捨てられない）。
fn run_follow(
    response: &mut Response,
    slot: Option<Slot>,
    stream: &mut TcpStream,
    shared: &Shared,
) {
    if let (Some(follow), Some(_slot)) = (response.follow.take(), slot) {
        follow(&mut Stream::new(stream, &shared.stopped));
    }
}

// 入口の検査を通ったものだけ、道の返事を作る。
// unwrap_or_else(|| 式) は、None のときだけクロージャを動かして値を作る。入口の検査で断られなかったときだけ、道の返事を作る。
fn answer(request: &Request, guard: &Guard, handler: &Handler) -> Response {
    guard.check(request).unwrap_or_else(|| handler(request))
}

#[cfg(test)]
mod tests {
    // テストでは、上の部分を super から使う。
    use super::{Config, Handler, MAX_CONNECTIONS, Server, Stopper};
    use crate::http::{Request, Response};
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    // 待ち受けを別のスレッドで動かす。止めるときは stop。
    // JoinHandle<()> は、別のスレッドの終わりを待つための札。Option に入れて、Drop で take() して待つ。
    struct Running {
        join: Option<JoinHandle<()>>,
        port: u16,
        stopper: Stopper,
    }

    impl Running {
        // Arc::new(|request: &Request| ...) は、関数を Arc に入れて Handler にする。thread::spawn(move || server.run()) で、待ち受けを別のスレッドで動かす。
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

        // TcpStream で、本物のソケットにつないで送る。read_to_string は、相手が閉じるまで読む。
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

    // テストが終わるときに、止めて、スレッドの終わりを待つ。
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
    // (0..MAX_CONNECTIONS).map(|_| ...).collect() は、0 から 63 まで、何も送らない接続を作って並べる。drop(idle) で、まとめて閉じる。while は、条件が true の間繰り返す（受け付けが数えるまで、少し待って何度か試す）。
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

    #[test]
    // 503 を返した相手が接続を開けたままでも、受け付けのスレッドは止まらず、次の接続にすぐ 503 を返す。
    // let mut first = [0_u8; 12] は、先頭の 12 バイト（HTTP/1.1 503）だけ読む入れ物。first は drop せずに、最後まで開けたままにする。
    fn 満杯の_503_のあとで相手が開けたままでも_受け付けは止まらない() {
        let running = Running::start(&[]);
        let idle: Vec<TcpStream> = (0..MAX_CONNECTIONS)
            .map(|_| TcpStream::connect(("127.0.0.1", running.port)).expect("つながるはず"))
            .collect();
        let request = format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", running.port);
        // String::new() は空の文字。warm は、受け付けが満杯を数え終わったことを確かめる試し打ち。
        let mut warm = String::new();
        let start = Instant::now();
        while !warm.starts_with("HTTP/1.1 503") && start.elapsed() < Duration::from_secs(5) {
            warm = running.send(&request);
        }
        let mut open = TcpStream::connect(("127.0.0.1", running.port)).expect("つながるはず");
        open.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("決められるはず");
        open.write_all(request.as_bytes()).expect("送れるはず");
        let mut first = [0_u8; 12];
        // read_exact は、入れ物がいっぱいになるまで読む。足りなければ失敗（expect で止まる）。
        open.read_exact(&mut first).expect("503 が届くはず");

        let started = Instant::now();
        let next = running.send(&request);
        // elapsed() は、started からの経過の時間（Duration）。
        let waited = started.elapsed();

        assert_eq!(&first, b"HTTP/1.1 503");
        assert!(next.starts_with("HTTP/1.1 503"));
        assert!(
            // Duration どうしは < で比べられる。次の行の {waited:?} は、Debug の形で出す。
            waited < Duration::from_millis(500),
            "待たされた: {waited:?}"
        );
        drop(open);
        drop(idle);
    }
}
