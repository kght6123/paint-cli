// project.json の変更を、更新時刻と大きさのポーリング（一定の間隔で調べる）で知る。外のクレート（notify など）は使わない。
// read_file_limited は、通常のファイルだけを、上限まで読む（fs_io.rs で説明済み）。
use crate::fs_io::{io_error, read_file_limited};
use crate::project_json::parse_project;
use paint_usecase::error::Error;
use paint_usecase::watch::{ProjectWatcher, Stamp};
use std::fs;
use std::path::{Path, PathBuf};
// thread::sleep(時間) は、そのスレッドを、決めた時間だけ止める。
use std::thread;
// UNIX_EPOCH は、1970 年 1 月 1 日 0 時（時刻の数え始め）。
use std::time::{Duration, Instant, UNIX_EPOCH};

// project.json を読むときの大きさの上限（通常のファイルだけを、ここまで読む）。
// 64 * 1024 * 1024 は 64 MiB。
const MAX_PROJECT_BYTES: u64 = 64 * 1024 * 1024;

// 調べる間隔。
// 50 ミリ秒ごとに、ファイルの情報を調べる。
const POLL_INTERVAL: Duration = Duration::from_millis(50);

// project.json を見張る。保存は rename で置き換えるので、更新時刻か大きさが変わる。
// mtime は、更新時刻（modified time）のこと。ファイルの中身は見ず、更新時刻と大きさだけを見る。
pub struct MtimeWatcher {
    path: PathBuf,
}

impl MtimeWatcher {
    // project_dir は、.paint の親のフォルダ。
    #[must_use]
    // Path は借りたパス、PathBuf は持ち主のあるパス。join は、パスをつなぐ（fs_io.rs で説明済み）。
    pub fn new(project_dir: &Path) -> Self {
        Self {
            path: project_dir.join(".paint").join("project.json"),
        }
    }
}

// 約束（trait）を実装する。usecase の ProjectWatcher を、更新時刻で満たす。
impl ProjectWatcher for MtimeWatcher {
    // read_file_limited で読み、parse_project で Project にして、project_revision を返す。? は、失敗ならここで返す（エラーの型は同じ Error）。
    fn revision(&self) -> Result<u64, Error> {
        let bytes = read_file_limited(&self.path, MAX_PROJECT_BYTES)?;

        Ok(parse_project(&bytes)?.project_revision)
    }

    fn stamp(&self) -> Result<Stamp, Error> {
        let context = format!("{} を調べられません", self.path.display());
        // fs::metadata は、ファイルの情報（大きさ・更新時刻）を読む。中身は読まない。
        let meta = fs::metadata(&self.path).map_err(|error| io_error(&context, &error))?;
        // modified() は、更新時刻（SystemTime）。取れない環境では Err。
        let modified = meta
            .modified()
            .map_err(|error| io_error(&context, &error))?;
        // 1970 年より前の時刻は、0 として扱う。
        // duration_since(UNIX_EPOCH) は、1970 年からの長さ（1970 年より前なら Err）。map_or(0, |elapsed| ...) は、Err なら 0、Ok なら長さをナノ秒（as_nanos）にする。
        let nanos = modified
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());

        // Stamp { len: ..., modified_nanos: ... } で、目印を作る。len は、meta.len()（大きさ）。
        Ok(Stamp {
            len: meta.len(),
            modified_nanos: nanos,
        })
    }

    // deadline は、待つのをやめる時刻（いま + timeout）。loop で、調べる → 変わっていれば返す → 少し眠る、を繰り返す。
    fn wait(&self, since: Stamp, timeout: Duration) -> Result<Stamp, Error> {
        let deadline = Instant::now() + timeout;
        loop {
            let now = self.stamp()?;
            // saturating_duration_since は、期限を過ぎていれば 0 の長さを返す（引き算で負にならない）。
            let left = deadline.saturating_duration_since(Instant::now());
            // != は「等しくない」。変わった、または時間切れなら、いまの目印を返す（変わっていなければ since と同じ目印になる）。
            if now != since || left.is_zero() {
                return Ok(now);
            }
            // min は 2 つの小さいほう。残りの時間より長くは眠らない。
            thread::sleep(POLL_INTERVAL.min(left));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MtimeWatcher;
    use crate::fs_io::write_atomic;
    use crate::project_json::project_json;
    use crate::test_dir::TestDir;
    use paint_usecase::error::Error;
    use paint_usecase::store::{ImageRef, Project};
    use paint_usecase::watch::ProjectWatcher;
    use std::fs;
    use std::thread;
    use std::time::{Duration, Instant};

    // .paint/project.json を置いた一時フォルダ。
    // テスト用の補助関数。.paint/project.json を置いた一時フォルダを作る。
    fn project(label: &str) -> TestDir {
        let dir = TestDir::new(label);
        fs::create_dir_all(dir.path().join(".paint")).expect("作れる");
        write_atomic(&dir.path().join(".paint/project.json"), b"{}").expect("書ける");

        dir
    }

    #[test]
    // assert_ne!(左, 右) は、2 つが等しいとテストを落とす。thread::sleep で、少し時間をあけて、更新時刻が変わるようにする。
    fn 書き換えると目印が変わり_書き換えなければ同じ() {
        let dir = project("watch-stamp");
        let watcher = MtimeWatcher::new(dir.path());
        let before = watcher.stamp().expect("調べられる");

        let same = watcher.stamp().expect("調べられる");
        thread::sleep(Duration::from_millis(20));
        write_atomic(&dir.path().join(".paint/project.json"), b"{\"a\":1}").expect("書ける");
        let after = watcher.stamp().expect("調べられる");

        assert_eq!(before, same);
        assert_ne!(before, after);
    }

    #[test]
    // thread::spawn(move || { ... }) は、別のスレッドで書き込みを動かす。join() は、そのスレッドの終わりを待つ。
    fn 変わるまで待ち_変わったら新しい目印をすぐ返す() {
        let dir = project("watch-change");
        let watcher = MtimeWatcher::new(dir.path());
        let before = watcher.stamp().expect("調べられる");
        let path = dir.path().join(".paint/project.json");
        let writer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            write_atomic(&path, b"{\"a\":1}").expect("書ける");
        });
        let start = Instant::now();

        let after = watcher
            .wait(before, Duration::from_secs(10))
            .expect("待てる");
        let _ = writer.join();

        assert_ne!(after, before);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn 変わらなければ_時間切れで同じ目印を返す() {
        let dir = project("watch-timeout");
        let watcher = MtimeWatcher::new(dir.path());
        let before = watcher.stamp().expect("調べられる");
        let start = Instant::now();

        let after = watcher
            .wait(before, Duration::from_millis(200))
            .expect("待てる");

        assert_eq!(after, before);
        assert!(start.elapsed() >= Duration::from_millis(200));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    // Project { ... } をそのまま作って、project_json で JSON の文字にして保存する。assert_eq!(revision, Ok(7)) は、Result の Ok(7) と比べる。
    fn いまの_project_revision_を読む() {
        let dir = TestDir::new("watch-revision");
        fs::create_dir_all(dir.path().join(".paint")).expect("作れる");
        let project = Project {
            checkpoints: Vec::new(),
            image: ImageRef {
                blob: "b".to_string(),
                height: 1,
                width: 1,
            },
            last_seq: 1,
            next_region: 1,
            project_revision: 7,
            regions: Vec::new(),
        };
        let text = project_json(&project).to_string();
        write_atomic(&dir.path().join(".paint/project.json"), text.as_bytes()).expect("書ける");

        let revision = MtimeWatcher::new(dir.path()).revision();

        assert_eq!(revision, Ok(7));
    }

    #[test]
    fn 壊れた_project_json_の版は内部エラー() {
        let dir = project("watch-broken");

        let revision = MtimeWatcher::new(dir.path()).revision();

        assert!(matches!(revision, Err(Error::Internal(_))));
    }

    #[test]
    fn project_json_が無ければ対象なし() {
        let dir = TestDir::new("watch-missing");
        let watcher = MtimeWatcher::new(dir.path());

        assert!(matches!(watcher.stamp(), Err(Error::NotFound(_))));
        assert!(matches!(
            watcher.wait(
                paint_usecase::watch::Stamp {
                    len: 0,
                    modified_nanos: 0
                },
                Duration::from_millis(10)
            ),
            Err(Error::NotFound(_))
        ));
    }
}
