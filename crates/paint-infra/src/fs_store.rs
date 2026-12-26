use crate::fs_io::{io_error, read_file, write_atomic};
use crate::project_json::{log_line_json, parse_project, project_json};
use paint_usecase::error::Error;
use paint_usecase::store::{LogLine, Project, ProjectReader, Store};
// OpenOptions は、ファイルを開くときの細かい指定（追記・新規作成など）。TryLockError は、ロックを試して失敗したときの理由（std 1.89 から）。
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

// .paint/ フォルダへの保存（Store の実装）。dir は .paint の場所。
// _lock はロックをかけたファイル。使わないが、持っている間だけロックが続くので、FsStore と一緒に持ち回る（先頭の _ は「使わない」印）。
// FsStore が無くなるとファイルも閉じ、ロックも外れる。
pub struct FsStore {
    dir: PathBuf,
    _lock: File,
}

impl FsStore {
    /// プロジェクトのフォルダに .paint/ を新しく作り、ロックを取る。
    /// # Errors
    /// すでに .paint があるとき、またはロックを取れないとき（`Error::Conflict`）、作れないとき。
    // join は、パスをつなぐ。
    pub fn create(project_dir: &Path) -> Result<Self, Error> {
        let dir = project_dir.join(".paint");
        let lock = create_layout(&dir)?;

        // Self { 名前, 名前: 値 } で作る。名前だけの dir は、同じ名前の変数 dir を入れる省略。
        Ok(Self { dir, _lock: lock })
    }

    /// すでにある .paint/ を開き、ロックを取る（読むときも、他の paint と同時には開かない）。
    /// # Errors
    /// .paint が無いとき（`Error::NotFound`）、ロックを取れないとき（`Error::Conflict`）。
    pub fn open(project_dir: &Path) -> Result<Self, Error> {
        let dir = project_dir.join(".paint");
        let lock = open_layout(&dir)?;

        Ok(Self { dir, _lock: lock })
    }
}

// 読む約束（usecase が決めた）を、ファイルで実装する。
impl ProjectReader for FsStore {
    // blob_path で名前を確かめてから読む（project.json が書き換えられていても、.paint の外は読まない）。
    fn read_blob(&self, hash: &str) -> Result<Vec<u8>, Error> {
        let path = blob_path(&self.dir, hash)?;

        read_file(&path)
    }

    fn read_project(&self) -> Result<Project, Error> {
        // 読んだバイト列を、project_json.rs の parse_project で Project にする。
        let bytes = read_file(&self.dir.join("project.json"))?;

        parse_project(&bytes)
    }
}

// Store の約束（usecase が決めた）を、ファイルで実装する。
impl Store for FsStore {
    // ログ（log.ndjson）に1行足す。1行は JSON で、最後に改行を付ける（NDJSON は、1行に1つの JSON を並べた形式）。
    fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
        let path = self.dir.join("log.ndjson");
        let text = format!("{}\n", log_line_json(line));
        let context = format!("{} に追記できません", path.display());

        // write_atomic と同じく、? をまとめて使うためのクロージャ。
        let append = || -> io::Result<()> {
            // append(true) は、いつも末尾に書く指定。create(true) は、無ければ作る。メソッドを . でつなげて指定を重ねる。
            let mut file = OpenOptions::new().append(true).create(true).open(&path)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()
        };
        append().map_err(|error| io_error(&context, &error))
    }

    // 画素を .paint/blobs/<ハッシュ> に置く。名前は blob_path で確かめてから使う。
    fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error> {
        let path = blob_path(&self.dir, hash)?;

        // 戻り値の Result をそのまま返す（; なし）。
        write_atomic(&path, pixels)
    }

    // project.json は、一時ファイル経由の rename で置き換える。保存の最後の段。
    fn write_project(&mut self, project: &Project) -> Result<(), Error> {
        let path = self.dir.join("project.json");
        let text = project_json(project).to_string();

        write_atomic(&path, text.as_bytes())
    }
}

// blob の置き場所を作る。ハッシュは 16 進の64文字だけ許す。../ などを含む名前で、.paint の外に書かれないようにする。
fn blob_path(dir: &Path, hash: &str) -> Result<PathBuf, Error> {
    // && は「かつ」。bytes() は文字をバイトにして並べ、all(条件) は全部が条件を満たすか。is_ascii_hexdigit は 0-9 a-f A-F か。
    let is_hash = hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
    // ! は「でない」。
    if !is_hash {
        return Err(Error::Internal(format!("blob の名前が不正です: {hash}")));
    }
    Ok(dir.join("blobs").join(hash))
}

// .paint/ と .paint/blobs/ を作り、ロックを取る。create_dir は、すでにあれば失敗する（それが「二重 init」の印になる）。
fn create_layout(dir: &Path) -> Result<File, Error> {
    fs::create_dir(dir).map_err(|error| create_error(dir, &error))?;
    fs::create_dir(dir.join("blobs")).map_err(|error| io_error("blobs を作れません", &error))?;
    lock_file(dir)
}

// .paint がすでにあるなら競合（終了コード4）、それ以外は io_error と同じ。
// .paint/ があるか見て、あればロックを取る。無ければ対象なし（終了コード3）。is_dir() は、フォルダかどうか。
fn open_layout(dir: &Path) -> Result<File, Error> {
    if !dir.is_dir() {
        return Err(Error::NotFound(format!(
            "{} がありません。先に paint init を実行してください",
            dir.display()
        )));
    }
    lock_file(dir)
}

fn create_error(dir: &Path, error: &io::Error) -> Error {
    if error.kind() == io::ErrorKind::AlreadyExists {
        return Error::Conflict(format!("{} は作成済みです", dir.display()));
    }
    io_error(&format!("{} を作れません", dir.display()), error)
}

// ロック用のファイル（.paint/lock）を開いて、try_lock で排他ロックを試す。
// 排他ロックは、同時に1つの paint しか持てない。ファイルがあるかどうかではなく、OS のロックを見るので、paint が異常終了しても自動で外れる。
fn lock_file(dir: &Path) -> Result<File, Error> {
    let path = dir.join("lock");
    let file = OpenOptions::new()
        .create(true)
        // truncate(false) は、すでにあっても中身を空にしない。write(true) は書き込みで開く（ロックに必要）。
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|error| io_error("lock を開けません", &error))?;

    // try_lock は、待たずにロックを試す。取れたら Ok(())、他が持っていたら WouldBlock、それ以外の失敗は Error。
    // TryLockError の形は2つとも書く（_ で残りを括らない）。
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
    // テストでは、本物の一時フォルダに作って確かめる。
    use super::FsStore;
    use crate::test_dir::TestDir;
    use paint_usecase::error::Error;
    use paint_usecase::store::{ImageRef, LogLine, Project, ProjectReader, Store};
    use std::fs::{self, File};

    // テストで使う Project の見本。"a".repeat(64) は、a を64個並べた文字（16 進のハッシュの形）。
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

        // _store は使わないが、持っている間だけロックが続く。先頭の _ は「使わない」印。
        let _store = FsStore::create(dir.path()).expect("作れる");

        assert!(dir.path().join(".paint/blobs").is_dir());
        assert!(dir.path().join(".paint/lock").is_file());
    }

    #[test]
    fn すでに_paint_があれば競合になり中身は変わらない() {
        let dir = TestDir::new("fs_store_exists");
        let first = FsStore::create(dir.path()).expect("作れる");
        // drop は、値をここで捨てる（ファイルを閉じてロックを外す）。
        drop(first);
        fs::write(dir.path().join(".paint/keep"), b"x").expect("書ける");

        let second = FsStore::create(dir.path());

        // Err(Error::Conflict(_)) は、「失敗で、種類は Conflict」という形。
        assert!(matches!(second, Err(Error::Conflict(_))));
        assert!(dir.path().join(".paint/keep").is_file());
    }

    #[test]
    fn 作っている間は他の手が_lock_を取れない() {
        let dir = TestDir::new("fs_store_lock");
        let _store = FsStore::create(dir.path()).expect("作れる");

        // 別の手でも同じ lock ファイルを開き、try_lock が失敗する（ロックが効いている）ことを見る。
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

        // ../ を含む名前は、.paint の外を指せてしまうので断る。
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
        // lines() は行ごと、collect() は並べて Vec にする。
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

    #[test]
    // 書いたあとに drop でロックを外し、開き直して、同じ中身が読めることを見る。vec![...] は Vec を作るマクロ。
    fn 書いたプロジェクトと_blob_は開き直して読める() {
        let dir = TestDir::new("fs_store_reopen");
        let hash = "c".repeat(64);
        let mut store = FsStore::create(dir.path()).expect("作れる");
        store.put_blob(&hash, &[9, 8, 7, 6]).expect("書ける");
        store.write_project(&project()).expect("書ける");
        drop(store);

        let reopened = FsStore::open(dir.path()).expect("開ける");

        assert_eq!(reopened.read_project(), Ok(project()));
        assert_eq!(reopened.read_blob(&hash), Ok(vec![9, 8, 7, 6]));
    }

    #[test]
    fn paint_が無ければ開けず対象なしになる() {
        let dir = TestDir::new("fs_store_open_missing");

        let result = FsStore::open(dir.path());

        assert!(matches!(result, Err(Error::NotFound(_))));
        assert!(!dir.path().join(".paint").exists());
    }

    #[test]
    fn 他の手がロックを持っていれば開けず競合になる() {
        let dir = TestDir::new("fs_store_open_locked");
        // _holder は、ロックを持ち続けるために変数に入れておく。
        let _holder = FsStore::create(dir.path()).expect("作れる");

        let result = FsStore::open(dir.path());

        assert!(matches!(result, Err(Error::Conflict(_))));
    }

    #[test]
    fn 無い_blob_を読むと対象なしになる() {
        let dir = TestDir::new("fs_store_blob_missing");
        let store = FsStore::create(dir.path()).expect("作れる");

        let result = store.read_blob(&"d".repeat(64));

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn ハッシュでない名前の_blob_は読まない() {
        let dir = TestDir::new("fs_store_blob_bad_name");
        let store = FsStore::create(dir.path()).expect("作れる");

        let result = store.read_blob("../project.json");

        assert!(matches!(result, Err(Error::Internal(_))));
    }
}
