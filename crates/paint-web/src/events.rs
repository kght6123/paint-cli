// GET /api/events: SSE（Server-Sent Events）。project.json が変わるたびに、event: project と data: {"project_revision": N} を流す。
// 変更の監視は、paint-usecase の約束（ProjectWatcher）で受け取る。実装（更新時刻のポーリング）は paint-infra にあり、paint-cli が渡す。
use crate::http::{Response, Stream};
use paint_usecase::error::Error;
use paint_usecase::watch::{ProjectWatcher, Stamp};
// json! は、JSON を書いた形のまま作るマクロ（http.rs で説明済み）。
use serde_json::json;
// Arc は、値を複数のスレッドで持ち合う入れ物（server.rs で説明済み）。
use std::sync::Arc;
use std::time::{Duration, Instant};

// 変更を確かめる間隔と、何も無いときにコメントを送る間隔（途中のプロキシに切られないため。切断の検出は、確かめる間隔ごと）。
// Duration::from_secs(15) は 15 秒、from_millis(250) は 250 ミリ秒。
const KEEP_ALIVE: Duration = Duration::from_secs(15);
const TICK: Duration = Duration::from_millis(250);

// SSE の設定。watcher は paint-cli が渡す。
// Clone を付けると .clone() で複製できる。中の Arc は、複製しても中身は 1 つのまま（持ち主が増えるだけ）。
#[derive(Clone)]
// Arc<dyn ProjectWatcher> は、「ProjectWatcher の約束を満たす何か」を Arc に入れたもの（dyn は、実際の型を実行時に決める印）。本物は paint-infra の MtimeWatcher で、paint-cli が渡す。paint-web はそれを知らない。
pub struct Events {
    pub keep_alive: Duration,
    pub tick: Duration,
    pub watcher: Arc<dyn ProjectWatcher>,
}

// 1 つの接続で、いま覚えている状態。
// 1 つの接続の途中の状態。stamp は最後に見た目印、revision は最後に知らせた版、last_sent は最後に何か送った時刻。
struct Follower {
    keep_alive: Duration,
    last_sent: Instant,
    revision: u64,
    stamp: Stamp,
    tick: Duration,
    watcher: Arc<dyn ProjectWatcher>,
}

impl Events {
    #[must_use]
    // 既定の間隔（250 ミリ秒ごとに確かめ、15 秒何も無ければコメントを送る）で作る。
    pub fn new(watcher: Arc<dyn ProjectWatcher>) -> Self {
        Self {
            keep_alive: KEEP_ALIVE,
            tick: TICK,
            watcher,
        }
    }
}

impl Follower {
    // 受け取った目印と版を覚えて、最初のイベント（いまの版）を送る。目印を先に取るので、間に起きた変更は、次の確認で見つかる。
    // Option<Self> を返す。? は Option でも使える（None ならその場で None を返す）。.ok()? は、Result を Option にして、失敗ならそのまま None にする。
    fn start(
        events: &Events,
        stamp: Stamp,
        revision: u64,
        stream: &mut Stream<'_>,
    ) -> Option<Self> {
        // \n は改行。SSE は、空行（\n\n）がイベントの区切り。retry: 2000 は、切れたときに 2 秒後に再接続する、という知らせ。
        let first = format!("retry: 2000\n\n{}", project_event(revision));
        stream.send(&first).ok()?;

        // 最初のイベントを送れたときだけ、状態を作って返す。Arc::clone(&events.watcher) は、持ち主を 1 人増やす。
        Some(Self {
            keep_alive: events.keep_alive,
            last_sent: Instant::now(),
            revision,
            stamp,
            tick: events.tick,
            watcher: Arc::clone(&events.watcher),
        })
    }

    // 1 回ぶん待って、変わっていれば知らせ、何も無ければ間隔ごとにコメントを送る。続けてよければ true。
    // &mut self は、自分を書き換える借り方。戻り値の bool は、true なら続ける、false なら終わる。
    fn step(&mut self, stream: &mut Stream<'_>) -> bool {
        // let Ok(値) = 式 else { } は、Err なら else に進む（ここでは false を返して終わる）。wait は、変わるか tick が過ぎるまで待つ。
        let Ok(now) = self.watcher.wait(self.stamp, self.tick) else {
            return false;
        };
        // 目印が変わっていれば、新しい目印を覚えて、版を確かめて知らせる。
        if now != self.stamp {
            self.stamp = now;
            return self.notify(stream);
        }
        // elapsed() は、その時刻からの経過時間。: で始まる行は、SSE のコメント（ブラウザは無視する）。何も無くても定期的に書くことで、途中のプロキシに切られず、相手が切れていれば書けずに気づける。
        if self.last_sent.elapsed() >= self.keep_alive {
            self.last_sent = Instant::now();
            return stream.send(": keep-alive\n\n").is_ok();
        }

        true
    }

    // 版が変わっていれば送る。読めなかったとき（壊れている）は、送らずに続ける。
    // 版を読み直して、前と違うときだけ送る。読めなかったときは、送らずに続ける。
    fn notify(&mut self, stream: &mut Stream<'_>) -> bool {
        let Ok(revision) = self.watcher.revision() else {
            return true;
        };
        if revision == self.revision {
            return true;
        }
        self.revision = revision;
        self.last_sent = Instant::now();

        stream.send(&project_event(revision)).is_ok()
    }
}

/// イベントの流れの返事を作る。最初の目印と版は、返事を書く前に読む（読めなければ、見出しを書かずに失敗を返す）。流すのは、接続ごとのスレッドの中（返事を書いたあと）。
/// # Errors
/// project.json が無い・読めない・壊れているとき（呼ぶ側が 404・500 などの JSON にする）。
// Result<Response, Error> は、成功なら返事、失敗なら usecase の Error。
pub fn stream(events: &Events) -> Result<Response, Error> {
    // ? は、失敗ならその場で Err を返す。ここで失敗すれば、200 の見出しは書かれない。
    let stamp = events.watcher.stamp()?;
    let revision = events.watcher.revision()?;
    let events = events.clone();

    // Response::events(Box::new(move |stream| { ... })) は、返事を作る。Box::new(...) は、クロージャを箱に入れる。move は、外の変数（events・stamp・revision）の持ち主をクロージャの中に移す（スレッドの中で後から動かすので、借りたままにできない）。
    Ok(Response::events(Box::new(
        move |stream: &mut Stream<'_>| {
            let Some(mut follower) = Follower::start(&events, stamp, revision, stream) else {
                return;
            };
            // {} の中は空。条件（まだ開いている、かつ 1 回ぶん続けられた）が true の間、繰り返す。切断か、止める指示か、書き込みの失敗で抜ける。
            while stream.is_open() && follower.step(stream) {}
        },
    )))
}

// イベント 1 つ分の文字。
// event: と data: の 2 行と空行。data は 1 行の JSON（json! で作る）。
fn project_event(revision: u64) -> String {
    format!(
        "event: project\ndata: {}\n\n",
        json!({ "project_revision": revision })
    )
}

#[cfg(test)]
mod tests {
    // テストでは、上の部分を super から使う。
    use super::Events;
    use crate::api::handle;
    use crate::app::handler;
    use crate::server::{Config, MAX_STREAMS, Server, Stopper};
    use crate::testing::{FakeCodec, FakeWatcher, MemorySource, get};
    use paint_usecase::error::Error;
    use paint_usecase::watch::{ProjectWatcher, Stamp};
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    const WAIT: Duration = Duration::from_secs(5);

    // 待ち受けを別のスレッドで動かし、偽物の監視を持つ。
    // 待ち受けを別のスレッドで動かし、偽物の監視（FakeWatcher）を持つ。bump() で版を進めると、変更があったことになる。
    struct Live {
        join: Option<JoinHandle<()>>,
        port: u16,
        stopper: Stopper,
        watcher: Arc<FakeWatcher>,
    }

    impl Live {
        // handler(open, FakeCodec, events) で、本物と同じ道（paint-web の組み立て）を動かす。open は、メモリ上の保存を返すクロージャ。Ok::<MemorySource, Error>(...) は、成功の型と失敗の型を指定した書き方。
        fn start(tick: Duration, keep_alive: Duration) -> Self {
            let watcher = FakeWatcher::new(4);
            let events = Events {
                keep_alive,
                tick,
                watcher: watcher.clone(),
            };
            let open = || Ok::<MemorySource, Error>(MemorySource::sample());
            let server = Server::bind(
                &Config {
                    allow_hosts: Vec::new(),
                    port: 0,
                },
                handler(open, FakeCodec, events),
            )
            .expect("開けるはず");
            let (port, stopper) = (server.addr().port(), server.stopper());
            let join = thread::spawn(move || server.run());

            Self {
                join: Some(join),
                port,
                stopper,
                watcher,
            }
        }

        fn request(&self, method: &str) -> TcpStream {
            let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("つながるはず");
            stream
                .write_all(
                    format!(
                        "{method} /api/events HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
                        self.port
                    )
                    .as_bytes(),
                )
                .expect("送れるはず");

            stream
        }
    }

    impl Drop for Live {
        fn drop(&mut self) {
            self.stopper.stop();
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    // 目印も版も読めない偽物の監視（project.json が壊れている、など）。
    // 中身の無い構造体。約束（ProjectWatcher）を満たすためだけの偽物で、どの関数も Err を返す。
    struct Broken;

    impl ProjectWatcher for Broken {
        fn revision(&self) -> Result<u64, Error> {
            Err(Error::Internal(
                "/secret/project.json が読めない".to_string(),
            ))
        }

        fn stamp(&self) -> Result<Stamp, Error> {
            Err(Error::Internal(
                "/secret/project.json が読めない".to_string(),
            ))
        }

        fn wait(&self, _since: Stamp, _timeout: Duration) -> Result<Stamp, Error> {
            Err(Error::Internal(
                "/secret/project.json が読めない".to_string(),
            ))
        }
    }

    // needle が出るまで読む。時間内に出なければ、それまでに読んだ文字を返す。
    // needle が出るまで読む。deadline までの残り時間を、読む待ち時間にする。checked_duration_since は、過ぎていれば None。Ok(0) | Err(_) は、閉じた、または時間切れ。
    fn read_until(stream: &mut TcpStream, needle: &str, wait: Duration) -> String {
        let deadline = Instant::now() + wait;
        let mut text = String::new();
        let mut chunk = [0_u8; 1024];
        while !text.contains(needle) {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            stream
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))
                .expect("決められるはず");
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(count) => text.push_str(&String::from_utf8_lossy(&chunk[..count])),
            }
        }

        text
    }

    fn fast() -> Live {
        Live::start(Duration::from_millis(10), Duration::from_secs(60))
    }

    #[test]
    // ends_with は、文字の終わりが合うか。bump() のあとに、次の版（5、6）のイベントが届くことを確かめる。
    fn 接続するといまの版を知らせ_版が変わるたびに新しい版を知らせる() {
        let live = fast();
        let mut stream = live.request("GET");

        let first = read_until(&mut stream, "\"project_revision\":4}\n\n", WAIT);
        live.watcher.bump();
        let second = read_until(&mut stream, "\"project_revision\":5}\n\n", WAIT);
        live.watcher.bump();
        let third = read_until(&mut stream, "\"project_revision\":6}\n\n", WAIT);

        assert!(first.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(first.contains("Content-Type: text/event-stream"));
        assert!(!first.contains("Content-Length"));
        assert!(
            first.contains("retry: 2000\n\nevent: project\ndata: {\"project_revision\":4}\n\n")
        );
        assert!(second.ends_with("event: project\ndata: {\"project_revision\":5}\n\n"));
        assert!(third.ends_with("event: project\ndata: {\"project_revision\":6}\n\n"));
    }

    #[test]
    fn 何も起きなければ_間隔ごとにコメントだけを送る() {
        let live = Live::start(Duration::from_millis(10), Duration::from_millis(50));
        let mut stream = live.request("GET");

        let text = read_until(&mut stream, ": keep-alive\n\n", WAIT);

        assert!(text.contains(": keep-alive\n\n"));
        assert_eq!(text.matches("event: project").count(), 1);
    }

    #[test]
    // (0..MAX_STREAMS).map(|_| ...).collect() で、上限ちょうどの接続を開いたままにする。さらに 1 つ開くと 503。drop(held) で、まとめて閉じる。
    fn イベントの接続は上限があり_超えたら_503_で_普通の_api_は答える() {
        let live = fast();
        let held: Vec<TcpStream> = (0..MAX_STREAMS)
            .map(|_| {
                let mut stream = live.request("GET");
                let _ = read_until(&mut stream, "event: project", WAIT);
                stream
            })
            .collect();
        let mut over = live.request("GET");
        let mut api = TcpStream::connect(("127.0.0.1", live.port)).expect("つながるはず");
        api.write_all(
            format!(
                "GET /api/project HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
                live.port
            )
            .as_bytes(),
        )
        .expect("送れるはず");

        let refused = read_until(&mut over, "busy_streams", WAIT);
        let normal = read_until(&mut api, "HTTP/1.1 200", WAIT);
        drop(held);

        assert!(refused.starts_with("HTTP/1.1 503 Service Unavailable\r\n"));
        assert!(normal.starts_with("HTTP/1.1 200 OK\r\n"));
    }

    #[test]
    // 接続を全部閉じたあと、新しい接続が通る（枠が戻っている）まで、繰り返して確かめる。
    fn 相手が切れたら流れを終えて枠を返し_またつなげる() {
        let live = fast();
        let held: Vec<TcpStream> = (0..MAX_STREAMS).map(|_| live.request("GET")).collect();
        thread::sleep(Duration::from_millis(100));
        drop(held);

        let mut status = String::new();
        let start = Instant::now();
        while !status.starts_with("HTTP/1.1 200") && start.elapsed() < WAIT {
            let mut stream = live.request("GET");
            status = read_until(&mut stream, "event: project", Duration::from_secs(1));
        }

        assert!(status.starts_with("HTTP/1.1 200 OK\r\n"));
    }

    #[test]
    // stopper.stop() のあと、read が Ok(0)（相手が閉じた）になる。matches!(値, 形) は、形に当てはまるかを true か false で返す。
    fn サーバーを止めると流れも終わる() {
        let live = fast();
        let mut stream = live.request("GET");
        let _ = read_until(&mut stream, "event: project", WAIT);

        live.stopper.stop();
        let rest = read_until(&mut stream, "never-appears", WAIT);

        assert!(!rest.contains("never-appears"));
        let mut byte = [0_u8; 1];
        assert!(matches!(stream.read(&mut byte), Ok(0)));
    }

    #[test]
    fn head_は流れを開かず_長さ_0_の見出しだけで終わる() {
        let live = fast();
        let mut stream = live.request("HEAD");

        let mut text = String::new();
        stream.set_read_timeout(Some(WAIT)).expect("決められるはず");
        let _ = stream.read_to_string(&mut text);

        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Content-Length: 0\r\n"));
        assert!(text.ends_with("\r\n\r\n"));
    }

    #[test]
    // 最初の目印と版を読めないときは、200 の見出しだけ送って黙るのではなく、見出しを書く前に 500 の JSON を返す（内部の事情は出さない）。
    // handle は、/api/events なら stream を呼び、失敗（Err）を error_response で JSON にして返す。from_slice は、バイトの並びを JSON の値にする。value["error"]["kind"] は、JSON の入れ子の値を取り出す。
    fn 最初の目印か版が読めなければ_500_の_json_で流れを始めない() {
        let events = Events::new(Arc::new(Broken));
        let open = || Ok::<MemorySource, Error>(MemorySource::sample());

        let response = handle(&get("/api/events", ""), &open, &FakeCodec, &events);

        let value: serde_json::Value = serde_json::from_slice(&response.body).expect("本文は JSON");
        assert_eq!(response.status, 500);
        assert_eq!(response.content_type, "application/json; charset=utf-8");
        assert_eq!(value["error"]["kind"], "internal");
        assert!(!String::from_utf8_lossy(&response.body).contains("secret"));
    }
}
