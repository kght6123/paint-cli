// GET /api/events: SSE（Server-Sent Events）。project.json が変わるたびに、event: project と data: {"project_revision": N} を流す。
// 変更の監視は、paint-usecase の約束（ProjectWatcher）で受け取る。実装（更新時刻のポーリング）は paint-infra にあり、paint-cli が渡す。
use crate::http::{Response, Stream};
use paint_usecase::watch::{ProjectWatcher, Stamp};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

// 変更を確かめる間隔と、何も無いときにコメントを送る間隔（途中のプロキシに切られないため。切断の検出は、確かめる間隔ごと）。
const KEEP_ALIVE: Duration = Duration::from_secs(15);
const TICK: Duration = Duration::from_millis(250);

// SSE の設定。watcher は paint-cli が渡す。
#[derive(Clone)]
pub struct Events {
    pub keep_alive: Duration,
    pub tick: Duration,
    pub watcher: Arc<dyn ProjectWatcher>,
}

// 1 つの接続で、いま覚えている状態。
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
    pub fn new(watcher: Arc<dyn ProjectWatcher>) -> Self {
        Self {
            keep_alive: KEEP_ALIVE,
            tick: TICK,
            watcher,
        }
    }
}

impl Follower {
    // 接続した時点の目印と版を覚えて、最初のイベント（いまの版）を送る。目印を先に取るので、間に起きた変更は、次の確認で見つかる。
    fn start(events: &Events, stream: &mut Stream<'_>) -> Option<Self> {
        let stamp = events.watcher.stamp().ok()?;
        let revision = events.watcher.revision().ok()?;
        let first = format!("retry: 2000\n\n{}", project_event(revision));
        stream.send(&first).ok()?;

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
    fn step(&mut self, stream: &mut Stream<'_>) -> bool {
        let Ok(now) = self.watcher.wait(self.stamp, self.tick) else {
            return false;
        };
        if now != self.stamp {
            self.stamp = now;
            return self.notify(stream);
        }
        if self.last_sent.elapsed() >= self.keep_alive {
            self.last_sent = Instant::now();
            return stream.send(": keep-alive\n\n").is_ok();
        }

        true
    }

    // 版が変わっていれば送る。読めなかったとき（壊れている）は、送らずに続ける。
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

/// イベントの流れの返事を作る。流すのは、接続ごとのスレッドの中（返事を書いたあと）。
#[must_use]
pub fn stream(events: &Events) -> Response {
    let events = events.clone();

    Response::events(Box::new(move |stream: &mut Stream<'_>| {
        let Some(mut follower) = Follower::start(&events, stream) else {
            return;
        };
        while stream.is_open() && follower.step(stream) {}
    }))
}

// イベント 1 つ分の文字。
fn project_event(revision: u64) -> String {
    format!(
        "event: project\ndata: {}\n\n",
        json!({ "project_revision": revision })
    )
}

#[cfg(test)]
mod tests {
    use super::Events;
    use crate::app::handler;
    use crate::server::{Config, MAX_STREAMS, Server, Stopper};
    use crate::testing::{FakeCodec, FakeWatcher, MemorySource};
    use paint_usecase::error::Error;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    const WAIT: Duration = Duration::from_secs(5);

    // 待ち受けを別のスレッドで動かし、偽物の監視を持つ。
    struct Live {
        join: Option<JoinHandle<()>>,
        port: u16,
        stopper: Stopper,
        watcher: Arc<FakeWatcher>,
    }

    impl Live {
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

    // needle が出るまで読む。時間内に出なければ、それまでに読んだ文字を返す。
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
}
