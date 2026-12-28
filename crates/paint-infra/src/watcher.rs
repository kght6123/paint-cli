// project.json の変更を、更新時刻と大きさのポーリング（一定の間隔で調べる）で知る。外のクレート（notify など）は使わない。
use crate::fs_io::{io_error, read_file_limited};
use crate::project_json::parse_project;
use paint_usecase::error::Error;
use paint_usecase::watch::{ProjectWatcher, Stamp};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

// project.json を読むときの大きさの上限（通常のファイルだけを、ここまで読む）。
const MAX_PROJECT_BYTES: u64 = 64 * 1024 * 1024;

// 調べる間隔。
const POLL_INTERVAL: Duration = Duration::from_millis(50);

// project.json を見張る。保存は rename で置き換えるので、更新時刻か大きさが変わる。
pub struct MtimeWatcher {
    path: PathBuf,
}

impl MtimeWatcher {
    // project_dir は、.paint の親のフォルダ。
    #[must_use]
    pub fn new(project_dir: &Path) -> Self {
        Self {
            path: project_dir.join(".paint").join("project.json"),
        }
    }
}

impl ProjectWatcher for MtimeWatcher {
    fn revision(&self) -> Result<u64, Error> {
        let bytes = read_file_limited(&self.path, MAX_PROJECT_BYTES)?;

        Ok(parse_project(&bytes)?.project_revision)
    }

    fn stamp(&self) -> Result<Stamp, Error> {
        let context = format!("{} を調べられません", self.path.display());
        let meta = fs::metadata(&self.path).map_err(|error| io_error(&context, &error))?;
        let modified = meta
            .modified()
            .map_err(|error| io_error(&context, &error))?;
        // 1970 年より前の時刻は、0 として扱う。
        let nanos = modified
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());

        Ok(Stamp {
            len: meta.len(),
            modified_nanos: nanos,
        })
    }

    fn wait(&self, since: Stamp, timeout: Duration) -> Result<Stamp, Error> {
        let deadline = Instant::now() + timeout;
        loop {
            let now = self.stamp()?;
            let left = deadline.saturating_duration_since(Instant::now());
            if now != since || left.is_zero() {
                return Ok(now);
            }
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
    fn project(label: &str) -> TestDir {
        let dir = TestDir::new(label);
        fs::create_dir_all(dir.path().join(".paint")).expect("作れる");
        write_atomic(&dir.path().join(".paint/project.json"), b"{}").expect("書ける");

        dir
    }

    #[test]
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
