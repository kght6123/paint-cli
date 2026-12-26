use crate::fs_io::{io_error, write_atomic};
use crate::project_json::{log_line_json, project_json};
use paint_usecase::error::Error;
use paint_usecase::store::{LogLine, Project, Store};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct FsStore {
    dir: PathBuf,
    _lock: File,
}

impl FsStore {
    pub fn create(project_dir: &Path) -> Result<Self, Error> {
        let dir = project_dir.join(".paint");
        let lock = create_layout(&dir)?;

        Ok(Self { dir, _lock: lock })
    }
}

impl Store for FsStore {
    fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
        let path = self.dir.join("log.ndjson");
        let text = format!("{}\n", log_line_json(line));
        let context = format!("{} に追記できません", path.display());

        let append = || -> io::Result<()> {
            let mut file = OpenOptions::new().append(true).create(true).open(&path)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()
        };
        append().map_err(|error| io_error(&context, &error))
    }

    fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error> {
        let path = blob_path(&self.dir, hash)?;

        write_atomic(&path, pixels)
    }

    fn write_project(&mut self, project: &Project) -> Result<(), Error> {
        let path = self.dir.join("project.json");
        let text = project_json(project).to_string();

        write_atomic(&path, text.as_bytes())
    }
}

fn blob_path(dir: &Path, hash: &str) -> Result<PathBuf, Error> {
    let is_hash = hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_hash {
        return Err(Error::Internal(format!("blob の名前が不正です: {hash}")));
    }
    Ok(dir.join("blobs").join(hash))
}

fn create_layout(dir: &Path) -> Result<File, Error> {
    fs::create_dir(dir).map_err(|error| create_error(dir, &error))?;
    fs::create_dir(dir.join("blobs")).map_err(|error| io_error("blobs を作れません", &error))?;
    lock_file(dir)
}

fn create_error(dir: &Path, error: &io::Error) -> Error {
    if error.kind() == io::ErrorKind::AlreadyExists {
        return Error::Conflict(format!("{} は作成済みです", dir.display()));
    }
    io_error(&format!("{} を作れません", dir.display()), error)
}

fn lock_file(dir: &Path) -> Result<File, Error> {
    let path = dir.join("lock");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|error| io_error("lock を開けません", &error))?;

    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::Conflict(
            "別の paint が使用中です（lock を取れません）".to_string(),
        )),
        Err(TryLockError::Error(error)) => Err(io_error("lock を取れません", &error)),
    }
}

#[cfg(test)]
mod tests {
    use super::FsStore;
    use crate::test_dir::TestDir;
    use paint_usecase::error::Error;
    use paint_usecase::store::{ImageRef, LogLine, Project, Store};
    use std::fs::{self, File};

    fn project() -> Project {
        Project {
            image: ImageRef {
                blob: "a".repeat(64),
                height: 1,
                width: 1,
            },
            last_seq: 1,
            project_revision: 1,
        }
    }

    #[test]
    fn 作ると_paint_の下に_blobs_と_lock_ができる() {
        let dir = TestDir::new("fs_store_create");

        let _store = FsStore::create(dir.path()).expect("作れる");

        assert!(dir.path().join(".paint/blobs").is_dir());
        assert!(dir.path().join(".paint/lock").is_file());
    }

    #[test]
    fn すでに_paint_があれば競合になり中身は変わらない() {
        let dir = TestDir::new("fs_store_exists");
        let first = FsStore::create(dir.path()).expect("作れる");
        drop(first);
        fs::write(dir.path().join(".paint/keep"), b"x").expect("書ける");

        let second = FsStore::create(dir.path());

        assert!(matches!(second, Err(Error::Conflict(_))));
        assert!(dir.path().join(".paint/keep").is_file());
    }

    #[test]
    fn 作っている間は他の手が_lock_を取れない() {
        let dir = TestDir::new("fs_store_lock");
        let _store = FsStore::create(dir.path()).expect("作れる");

        let other = File::options()
            .write(true)
            .open(dir.path().join(".paint/lock"))
            .expect("開ける");

        assert!(other.try_lock().is_err());
    }

    #[test]
    fn blob_はハッシュの名前で画素そのものが入る() {
        let dir = TestDir::new("fs_store_blob");
        let mut store = FsStore::create(dir.path()).expect("作れる");
        let hash = "b".repeat(64);

        store.put_blob(&hash, &[1, 2, 3, 4]).expect("書ける");

        let bytes = fs::read(dir.path().join(".paint/blobs").join(&hash)).expect("読める");
        assert_eq!(bytes, [1, 2, 3, 4]);
    }

    #[test]
    fn ハッシュでない名前の_blob_は書かない() {
        let dir = TestDir::new("fs_store_bad_blob");
        let mut store = FsStore::create(dir.path()).expect("作れる");

        let result = store.put_blob("../escape", &[0]);

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(!dir.path().join(".paint/escape").exists());
    }

    #[test]
    fn ログは1行ずつ足されて改行で終わる() {
        let dir = TestDir::new("fs_store_log");
        let mut store = FsStore::create(dir.path()).expect("作れる");
        let header = LogLine::Header {
            app_version: "0.1.0".to_string(),
            format: 1,
            input_blake3: "h".to_string(),
        };
        let init = LogLine::Init {
            image: project().image,
            seq: 1,
        };

        store.append_log(&header).expect("書ける");
        store.append_log(&init).expect("書ける");

        let text = fs::read_to_string(dir.path().join(".paint/log.ndjson")).expect("読める");
        assert!(text.ends_with('\n'));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("\"type\":\"header\""));
        assert!(lines[1].contains("\"seq\":1"));
    }

    #[test]
    fn プロジェクトは_json_で書かれ一時ファイルは残らない() {
        let dir = TestDir::new("fs_store_project");
        let mut store = FsStore::create(dir.path()).expect("作れる");

        store.write_project(&project()).expect("書ける");

        let text = fs::read_to_string(dir.path().join(".paint/project.json")).expect("読める");
        assert!(text.contains("\"last_seq\":1"));
        assert!(!dir.path().join(".paint/project.json.tmp").exists());
    }
}
