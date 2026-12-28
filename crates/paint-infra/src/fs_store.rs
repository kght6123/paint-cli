use crate::diffs::save_diff_in;
use crate::fs_io::{
    io_error, read_file, read_file_limited, sync_parent, unique_suffix, write_atomic,
};
use crate::project_json::{confirmed_log_len, log_line_json, parse_project, project_json};
use crate::views::save_view_in;
use paint_usecase::diff::{DiffInfo, DiffPngs, DiffSink};
use paint_usecase::error::Error;
use paint_usecase::store::{BlobSource, LogLine, Project, ProjectReader, Store};
use paint_usecase::view::{ViewInfo, ViewSink};
// OpenOptions は、ファイルを開くときの細かい指定（追記・新規作成など）。TryLockError は、ロックを試して失敗したときの理由（std 1.89 から）。
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

// 一時フォルダを「古い」とみなす時間。Duration は時間の長さ。from_secs(60) は 60 秒。作った直後の持ち主が lock を取る前に、横取りしないための余裕。
const STALE_AFTER: Duration = Duration::from_secs(60);

// 読むだけで開いた .paint/。共有ロックを持つので、読む paint どうしは同時に開ける。書く paint（FsStore）とは同時に開けない。
pub struct FsReader {
    dir: PathBuf,
    _lock: File,
}

// paint serve の閲覧用に開いた .paint/。ロックを取らず、何も書かない。書く paint の排他ロックにも、読む paint の共有ロックにも参加しない（排他は書き込みの直列化のためで、閲覧は邪魔も邪魔されもしない）。
// 途中の状態を読まない理由: project.json は write_atomic（一時ファイル → rename）で置き換わり、blob は project.json より先に書かれて消されない。だから、いつ読んでも、全部書けた project.json と、それが指す blob が読める。
pub struct FsViewer {
    dir: PathBuf,
}

// --blobs で渡した場所。読むだけで、ロックもかけず、何も書かない。
pub struct FsBlobs {
    dir: PathBuf,
}

// ロックの種類。Exclusive は排他（書く側。1つだけ）、Shared は共有（読む側。何人でも）。
enum Lock {
    Exclusive,
    Shared,
}

// .paint/ フォルダへの保存（Store の実装）。dir は .paint の場所。
// _lock はロックをかけたファイル。使わないが、持っている間だけロックが続くので、FsStore と一緒に持ち回る（先頭の _ は「使わない」印）。
// FsStore が無くなるとファイルも閉じ、ロックも外れる。
pub struct FsStore {
    dir: PathBuf,
    // pending は、確定（commit）したあとの名前。Some の間は、まだ確定していない。None は、確定済み（または既存を開いた）。
    pending: Option<PathBuf>,
    _lock: File,
}

impl FsStore {
    /// プロジェクトのフォルダに保存を組み立て始める。組み立ては .paint.tmp-<プロセス番号>-<連番> で行い、commit で .paint にする。
    /// 途中で止まっても、壊れた .paint は残らない（確定前に捨てれば一時フォルダも消す）。
    /// # Errors
    /// すでに .paint があるとき、またはロックを取れないとき（`Error::Conflict`）、作れないとき。
    // join は、パスをつなぐ。
    pub fn create(project_dir: &Path) -> Result<Self, Error> {
        let final_dir = project_dir.join(".paint");
        let temp_dir = project_dir.join(format!(".paint.tmp-{}", unique_suffix()));
        let lock = create_layout(project_dir, &final_dir, &temp_dir)?;

        // Self { 名前: 値, ... } で作る。dir は、いま書き込む場所（確定前は一時フォルダ）。pending は、確定したときの名前（Some なら、まだ確定していない）。
        Ok(Self {
            dir: temp_dir,
            pending: Some(final_dir),
            _lock: lock,
        })
    }

    /// すでにある .paint/ を、書くために開き、排他ロックを取る（他の paint が読み書きしている間は開けない）。
    /// # Errors
    /// .paint が無いとき（`Error::NotFound`）、ロックを取れないとき（`Error::Conflict`）。
    pub fn open(project_dir: &Path) -> Result<Self, Error> {
        let dir = project_dir.join(".paint");
        let lock = open_layout(&dir, Lock::Exclusive)?;

        Ok(Self {
            dir,
            pending: None,
            _lock: lock,
        })
    }
}

// 開くときに、フォルダがあるかだけを確かめる。
impl FsBlobs {
    /// --blobs の場所を開く。読むだけで、何も書かない。
    /// # Errors
    /// フォルダが無いとき（`Error::NotFound`）。
    pub fn open(dir: &Path, project_dir: &Path) -> Result<Self, Error> {
        if !dir.is_dir() {
            return Err(Error::NotFound(format!(
                "--blobs のフォルダ {} がありません",
                dir.display()
            )));
        }

        // リンクや .. を解いた実体の場所どうしを比べる。
        let dir = real_path(dir)?;
        let project_dir = real_path(project_dir)?;
        ensure_outside_temp(&dir, &project_dir)?;

        Ok(Self { dir })
    }
}

// .paint/blobs と同じ読み方（リンクは読まない、大きさの上限まで）。ハッシュは、使う側（usecase）が確かめる。
impl BlobSource for FsBlobs {
    fn read_source(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
        let path = self.dir.join(hash_name(hash)?);
        let limit = u64::try_from(expected_len).unwrap_or(u64::MAX);
        let bytes = read_blob_file(&path, limit)?;
        if bytes.len() != expected_len {
            return Err(Error::HashMismatch(format!(
                "blob {} の長さがログの画像の大きさと合いません（期待 {expected_len} バイト、実際 {} バイト）",
                path.display(),
                bytes.len()
            )));
        }

        Ok(bytes)
    }
}

impl FsReader {
    /// すでにある .paint/ を、読むために開く。共有ロックを取る。
    /// # Errors
    /// .paint が無いとき（`Error::NotFound`）、書く paint がロックを持っているとき（`Error::Conflict`）。
    pub fn open(project_dir: &Path) -> Result<Self, Error> {
        let dir = project_dir.join(".paint");
        let lock = open_layout(&dir, Lock::Shared)?;

        Ok(Self { dir, _lock: lock })
    }
}

impl FsViewer {
    /// すでにある .paint/ を、閲覧のために開く。ロックは取らない。
    /// # Errors
    /// .paint が無いとき（`Error::NotFound`）。
    // FsReader::open と同じ形だが、open_layout（フォルダの確認とロック）を使わず、フォルダの確認だけをする。is_dir() は、フォルダかどうか。
    pub fn open(project_dir: &Path) -> Result<Self, Error> {
        let dir = project_dir.join(".paint");
        if !dir.is_dir() {
            return Err(Error::NotFound(format!(
                "{} がありません。先に paint init を実行してください",
                dir.display()
            )));
        }

        // Self { dir } は、フィールド名 dir と同じ名前の変数 dir を渡す省略。ロックのファイルは持たないので、FsReader のような _lock の項目が無い。
        Ok(Self { dir })
    }
}

// 閲覧用も、読む約束を FsStore と同じ読み方で実装する。
impl ProjectReader for FsViewer {
    fn read_blob(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
        read_blob_in(&self.dir, hash, expected_len)
    }

    fn read_project(&self) -> Result<Project, Error> {
        read_project_in(&self.dir)
    }
}

// 読む約束を、ファイルで実装する。FsStore と同じ読み方を使う。
impl ProjectReader for FsReader {
    fn read_blob(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
        read_blob_in(&self.dir, hash, expected_len)
    }

    fn read_project(&self) -> Result<Project, Error> {
        read_project_in(&self.dir)
    }
}

// view の記録の約束を、読む側（FsReader）で実装する。.paint/views/ にだけ書き、project.json・log.ndjson・blobs は書き換えない（共有ロックのままでよい）。
impl ViewSink for FsReader {
    fn save_view(&self, png: &[u8], info: &ViewInfo) -> Result<String, Error> {
        save_view_in(&self.dir, png, info)
    }
}

// diff の記録の約束も、読む側（FsReader）で実装する。.paint/diffs/ にだけ書き、project.json・log.ndjson・blobs は書き換えない。
impl DiffSink for FsReader {
    fn save_diff(&self, pngs: &DiffPngs, info: &DiffInfo) -> Result<String, Error> {
        save_diff_in(&self.dir, pngs, info)
    }
}

// 確定しないまま FsStore が無くなるとき（失敗で途中で抜けたときなど）、できかけの一時フォルダを消す。確定済みなら何もしない。
impl Drop for FsStore {
    fn drop(&mut self) {
        if self.pending.is_some() {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

// 読む約束（usecase が決めた）を、ファイルで実装する。
impl ProjectReader for FsStore {
    fn read_blob(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
        read_blob_in(&self.dir, hash, expected_len)
    }

    fn read_project(&self) -> Result<Project, Error> {
        read_project_in(&self.dir)
    }
}

// Store の約束（usecase が決めた）を、ファイルで実装する。
impl Store for FsStore {
    // 組み立てた一時フォルダを .paint に rename して確定する。let ... else は、形が合わなければ else の中で抜ける（ここでは確定済みなら何もしない）。
    // .paint がすでにあって空でなければ rename は失敗し、競合（終了コード4）にする。成功したら、親フォルダも同期して名前の付け替えを残す。
    fn commit(&mut self) -> Result<(), Error> {
        let Some(final_dir) = self.pending.clone() else {
            return Ok(());
        };

        fs::rename(&self.dir, &final_dir).map_err(|error| create_error(&final_dir, &error))?;
        self.dir = final_dir;
        self.pending = None;
        sync_parent(&self.dir).map_err(|error| io_error("保存先を同期できません", &error))
    }

    // recover_log に、確定している last_seq を渡して切り詰める。
    fn discard_unconfirmed(&mut self, last_seq: u64) -> Result<(), Error> {
        recover_log(&self.dir, last_seq)
    }

    // ログ（log.ndjson）に1行足す。1行は JSON で、最後に改行を付ける（NDJSON は、1行に1つの JSON を並べた形式）。
    fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
        let path = self.dir.join("log.ndjson");
        let text = format!("{}\n", log_line_json(line));
        let context = format!("{} に追記できません", path.display());
        // 組み立て中（init の途中）だけ、ログを作ってよい。
        let create = self.pending.is_some();
        // 新しく作るときは、親フォルダも同期する（作ったファイルの名前が、停電で消えにくくなる）。
        let is_new = create && !path.exists();

        // write_atomic と同じく、? をまとめて使うためのクロージャ。
        let append = || -> io::Result<()> {
            // append(true) は、いつも末尾に書く指定。create(create) は、組み立て中（pending あり）だけ、無ければ作る。開いたあとに消えていたら、作らずに失敗する（消えたことに気づけるように）。メソッドを . でつなげて指定を重ねる。
            let mut file = OpenOptions::new().append(true).create(create).open(&path)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            if is_new {
                sync_parent(&path)?;
            }
            Ok(())
        };
        // 追記の前にもリンクを断る。リンクだと、先のファイルに足してしまう。
        reject_log_link(&path)?;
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

// canonicalize は、リンクと .. を解いた絶対パスを返す。
fn real_path(path: &Path) -> Result<PathBuf, Error> {
    fs::canonicalize(path).map_err(|error| {
        io_error(
            &format!("{} の場所を調べられません", path.display()),
            &error,
        )
    })
}

// strip_prefix は先頭の共通部分を取り除く（中に無ければ Err）。components().next() は残りの最初の名前。
// ok() は Result を Option にし、and_then と is_some_and でつなぐ。
fn ensure_outside_temp(dir: &Path, project_dir: &Path) -> Result<(), Error> {
    let inside_temp = dir
        .strip_prefix(project_dir)
        .ok()
        .and_then(|rest| rest.components().next())
        .is_some_and(|first| {
            first
                .as_os_str()
                .to_string_lossy()
                .starts_with(".paint.tmp-")
        });
    if inside_temp {
        return Err(Error::InvalidInput(format!(
            "--blobs のフォルダ {} は、作成用の一時フォルダ（.paint.tmp-*）の中にあります。掃除で消えることがあるので、別の場所に移してください",
            dir.display()
        )));
    }

    Ok(())
}

/// 新しいプロジェクトを作れる場所か（.paint がまだ無いか）だけを確かめる。
/// # Errors
/// すでに .paint があるとき（`Error::Conflict`）。
pub fn ensure_new_project(project_dir: &Path) -> Result<(), Error> {
    ensure_absent(&project_dir.join(".paint"))
}

// リカバリ。last_seq より後ろのログ行（未確定）と、半端な最後の行を切り詰める。Store::discard_unconfirmed から呼ばれ、record が書く前に動く。
fn recover_log(dir: &Path, last_seq: u64) -> Result<(), Error> {
    let path = dir.join("log.ndjson");
    // let ... else は、形が合わなければ else の中で抜ける。ログがまだ無いとき、確定した操作が無い（last_seq が 0）なら切り詰めるものが無いので何もせず終え、あるなら、失われたログなので、blob を書く前に断る（missing_log）。
    let Some(bytes) = read_log(&path)? else {
        return missing_log(last_seq);
    };
    // keep は、残すバイト数（確定している先頭部分の長さ）。
    let keep = confirmed_log_len(&bytes, last_seq)?;

    // 残す長さがファイル全体より短いときだけ、切り詰める（何も無ければ書き込まない）。
    if keep < bytes.len() {
        truncate(&path, keep)
            .map_err(|error| io_error("log.ndjson を切り詰められません", &error))?;
    }
    Ok(())
}

// log.ndjson が無いときの扱い。last_seq が 1 以上なら、確定した操作のログが無いので NotFound（終了コード3）。append_log が、開いたあとにログが消えたときに止まるのと同じ種類で、blob を書く前に止める。0 なら、まだ何も無いだけなので何もしない。
fn missing_log(last_seq: u64) -> Result<(), Error> {
    if last_seq > 0 {
        return Err(Error::NotFound(
            "log.ndjson が見つかりません（確定した操作があるのに、ログがありません）".to_string(),
        ));
    }
    Ok(())
}

// log.ndjson がリンク（シンボリックリンク）なら内部エラー（終了コード1）で断る。リンクの先（.paint の外）を、読んだり切り詰めたり追記したりしないため。無ければ何もしない。
fn reject_log_link(path: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(Error::Internal(format!(
            "{} はリンクです（.paint の外を指せてしまうので使いません）",
            path.display()
        ))),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error("log.ndjson を調べられません", &error)),
    }
}

// log.ndjson を読む。無ければ None（まだ何も書いていない）。
fn read_log(path: &Path) -> Result<Option<Vec<u8>>, Error> {
    // 読む前にリンクを断る（リンクなら、先のファイルを読まない）。
    reject_log_link(path)?;
    // match の腕の if は「ガード」。エラーの種類が NotFound のときだけ、None（無い）にする。ErrorKind は種類が増えるので、== で1つだけ比べる。
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error("log.ndjson を読めません", &error)),
    }
}

// ファイルを len バイトに切り詰めて、ディスクに同期する。
fn truncate(path: &Path, len: usize) -> io::Result<()> {
    // set_len は、ファイルの大きさを変える（短くすれば、後ろが切り落とされる）。sync_all で、ディスクに書き出させる。u64::try_from は usize を u64 に直す（入らなければ最大値）。
    let file = OpenOptions::new().write(true).open(path)?;
    // u64::try_from は usize を u64 に直す。入りきらなければ（実際には起きないが）io::Error にして返し、勝手な大きさに切り詰めない。
    let len =
        u64::try_from(len).map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    file.set_len(len)?;
    file.sync_all()
}

// dir（.paint）の blob を読む。
// blob_path で名前を確かめ（project.json が書き換えられていても、.paint の外は読まない）、reject_link でリンクを断り、read_file_limited で「通常のファイルか」と「あるべき長さを超えないか」を見ながら読み、check_len で長さが合うかを確かめる。
// FsStore と FsReader の両方が使うので、self ではなく、.paint の場所（dir）を受け取る。
fn read_blob_in(dir: &Path, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
    let path = blob_path(dir, hash)?;
    // u64::try_from は、usize を u64 に直す（入りきらなければ Err。その場合は最大値にして、上限なしと同じ扱いにする）。
    let limit = u64::try_from(expected_len).unwrap_or(u64::MAX);

    let bytes = read_blob_file(&path, limit)?;
    check_len(&bytes, expected_len)?;
    Ok(bytes)
}

// dir（.paint）の project.json を読む。
fn read_project_in(dir: &Path) -> Result<Project, Error> {
    // 読んだバイト列を、project_json.rs の parse_project で Project にする。
    let bytes = read_file(&dir.join("project.json"))?;

    parse_project(&bytes)
}

// blob の置き場所を作る。ハッシュは小文字の 16 進（0-9 a-f）の64文字だけ許す。大文字は同じ blob の別名になってしまうので断る。../ などを含む名前で、.paint の外に書かれないようにする。
fn blob_path(dir: &Path, hash: &str) -> Result<PathBuf, Error> {
    Ok(dir.join("blobs").join(hash_name(hash)?))
}

// ハッシュの形の名前だけを通す。.paint の blob と --blobs の blob の両方で使う。
fn hash_name(hash: &str) -> Result<&str, Error> {
    // && は「かつ」。bytes() は文字をバイトにして並べ、all(条件) は全部が条件を満たすか。is_ascii_hexdigit は 0-9 a-f A-F か。
    // matches!(値, 形) は、値がその形かを返す。b'0'..=b'9' は、文字 0 から 9 までの範囲（バイトで書く）。| は「または」。大文字の A-F は入れない。
    let is_hash = hash.len() == 64
        && hash
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    // ! は「でない」。
    if !is_hash {
        return Err(Error::Internal(format!("blob の名前が不正です: {hash}")));
    }
    Ok(hash)
}

// 読んだ blob の長さが、あるべき長さと同じかを確かめる。違えば HashMismatch（終了コード5）。途中で切れたファイルを断る（長すぎるものは、読む前に read_file_limited が断っている）。
fn check_len(bytes: &[u8], expected_len: usize) -> Result<(), Error> {
    if bytes.len() != expected_len {
        return Err(Error::HashMismatch(format!(
            "blob の長さが project.json と合いません（期待 {expected_len} バイト、実際 {} バイト）",
            bytes.len()
        )));
    }
    Ok(())
}

// read_file_limited は、大きすぎるものと通常のファイルでないものを InvalidInput（終了コード2）で断る。blob では、保存の中身が project.json と合わないことなので、HashMismatch（終了コード5）にそろえる。見つからない（3）などは、そのまま返す。
// if let は、形が合うときだけ中の処理をする。&error は借りるだけなので、合わなかったとき error をそのまま返せる。
// blob を読む。リンクは先に断り、そのあと上限つきで読む。
fn read_blob_file(path: &Path, limit: u64) -> Result<Vec<u8>, Error> {
    reject_link(path)?;
    read_file_limited(path, limit).map_err(blob_error)
}

// blob がリンク（シンボリックリンク）なら HashMismatch（終了コード5）で断る。fs::metadata はリンクの先を見てしまうので、リンクそのものを見る fs::symlink_metadata を使う。リンクを許すと、blob が .paint の外のファイルを指して、その中身を読めてしまう。--from の入力は、利用者が自分で選ぶファイルなので、リンクでも読む。
fn reject_link(path: &Path) -> Result<(), Error> {
    let meta = fs::symlink_metadata(path)
        .map_err(|error| io_error(&format!("{} を調べられません", path.display()), &error))?;
    if meta.file_type().is_symlink() {
        return Err(Error::HashMismatch(format!(
            "blob {} はリンクです（.paint の外を指せてしまうので読みません）",
            path.display()
        )));
    }
    Ok(())
}

fn blob_error(error: Error) -> Error {
    if let Error::InvalidInput(message) = &error {
        return Error::HashMismatch(format!("blob を読めません: {message}"));
    }
    error
}

// 一時フォルダ（temp_dir）に blobs/ を作り、ロックを取る。.paint（final_dir）がすでにあれば、その前に競合で断る。
fn create_layout(project_dir: &Path, final_dir: &Path, temp_dir: &Path) -> Result<File, Error> {
    ensure_absent(final_dir)?;
    remove_orphans(project_dir);
    fs::create_dir(temp_dir).map_err(|error| create_error(temp_dir, &error))?;
    fs::create_dir(temp_dir.join("blobs"))
        .map_err(|error| io_error("blobs を作れません", &error))?;
    lock_file(temp_dir, Lock::Exclusive)
}

// 強制終了で残った一時フォルダ（.paint.tmp-...）のうち、持ち主がいないものを消す。失敗しても気にしない（掃除は、できればやる程度）。
fn remove_orphans(project_dir: &Path) {
    // read_dir は、フォルダの中身の一覧。読めなければ、掃除をあきらめて戻る。
    let Ok(entries) = fs::read_dir(project_dir) else {
        return;
    };
    // filter_map(Result::ok) は、読めたものだけを残す。名前が .paint.tmp- で始まり、フォルダ（リンクではなく本物）のものだけを調べる。
    for entry in entries.filter_map(Result::ok) {
        let is_temp = entry
            .file_name()
            .to_string_lossy()
            .starts_with(".paint.tmp-");
        if is_temp && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_if_orphaned(&entry.path());
        }
    }
}

// lock が取れる（持ち主が終了している）、かつ古い一時フォルダだけを消す。lock がまだ無いものは、フォルダ自体が古いときだけ消す（作っている途中ではなく、lock を作る前に落ちたもの）。
fn remove_if_orphaned(dir: &Path) {
    // lock を読み書きで開く（create しないので、無ければ作らない）。排他ロック（try_lock）は、読み取り専用で開いたファイルでは取れない環境があるため、write(true) も付ける。無いとき（NotFound）は、フォルダ自体の古さで決める。ほかの理由で開けないときは触らない。
    let file = match OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join("lock"))
    {
        Ok(file) => file,
        Err(error) => {
            if error.kind() == io::ErrorKind::NotFound
                && fs::metadata(dir).is_ok_and(|meta| is_old(&meta))
            {
                let _ = fs::remove_dir_all(dir);
            }
            return;
        }
    };
    // try_lock が取れれば、持ち主はもういない（強制終了でも OS がロックを外す）。取れたら、そのフォルダを丸ごと消す。lock を持ったまま消すので、その間に他の掃除が入らない。
    if file.metadata().is_ok_and(|meta| is_old(&meta)) && file.try_lock().is_ok() {
        let _ = fs::remove_dir_all(dir);
    }
}

// 作成から STALE_AFTER 以上たっているか。作った直後の持ち主が lock を取る前に、横取りしないため。
// 最後に変えた時刻を作成時刻とみなす。lock には作ったあと何も書かない（書くと時刻が新しくなり、古さが分からなくなる）。
// 時刻が未来のとき（時計が戻った、時刻を進めて作られた）は、経過時間を出せず Err になる。その場合は「古くない」として、消さない。
// そのため、時計が戻ったまま、未来の時刻のものは、時計が追いつくまで掃除されずに残る（消し過ぎるより残るほうを選ぶ）。
pub(crate) fn is_old(meta: &fs::Metadata) -> bool {
    is_older_than(meta, STALE_AFTER)
}

// 最後に変えた時刻から limit 以上たっているか。is_old の本体で、views の掃除（もっと長い時間）も使う。
pub(crate) fn is_older_than(meta: &fs::Metadata, limit: Duration) -> bool {
    meta.modified()
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age >= limit)
}

// .paint がすでにあれば競合（終了コード4）。exists() は、あるかどうか。
fn ensure_absent(dir: &Path) -> Result<(), Error> {
    if dir.exists() {
        return Err(Error::Conflict(format!("{} は作成済みです", dir.display())));
    }
    Ok(())
}

// .paint/ があるか見て、あればロックを取る。無ければ対象なし（終了コード3）。is_dir() は、フォルダかどうか。
fn open_layout(dir: &Path, lock: Lock) -> Result<File, Error> {
    if !dir.is_dir() {
        return Err(Error::NotFound(format!(
            "{} がありません。先に paint init を実行してください",
            dir.display()
        )));
    }
    lock_file(dir, lock)
}

// .paint がすでにあるなら競合（終了コード4）、それ以外は io_error と同じ。
fn create_error(dir: &Path, error: &io::Error) -> Error {
    if error.kind() == io::ErrorKind::AlreadyExists
        || error.kind() == io::ErrorKind::DirectoryNotEmpty
    {
        return Error::Conflict(format!("{} は作成済みです", dir.display()));
    }
    io_error(&format!("{} を作れません", dir.display()), error)
}

// ロック用のファイル（.paint/lock）を開いて、種類（排他か共有）に合わせたロックを試す。
// 排他ロックは、同時に1つの paint しか持てない。共有ロックは、何人でも同時に持てるが、排他とは同時に持てない。ファイルがあるかどうかではなく、OS のロックを見るので、paint が異常終了しても自動で外れる。
fn lock_file(dir: &Path, lock: Lock) -> Result<File, Error> {
    let path = dir.join("lock");
    let file =
        open_lock_file(&path, &lock).map_err(|error| io_error("lock を開けません", &error))?;

    // try_lock は、待たずにロックを試す。取れたら Ok(())、他が持っていたら WouldBlock、それ以外の失敗は Error。
    // TryLockError の形は2つとも書く（_ で残りを括らない）。
    match try_lock(&file, &lock) {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::Conflict(
            "別の paint が使用中です（lock を取れません）".to_string(),
        )),
        Err(TryLockError::Error(error)) => Err(io_error("lock を取れません", &error)),
    }
}

// 排他のときは、無ければ作って、書き込みで開く。共有のときは、読み取りだけで開き、無くても作らない。
fn open_lock_file(path: &Path, lock: &Lock) -> io::Result<File> {
    match lock {
        Lock::Exclusive => OpenOptions::new()
            .create(true)
            // truncate(false) は、すでにあっても中身を空にしない。write(true) は書き込みで開く（ロックに必要）。
            .truncate(false)
            .write(true)
            .open(path),
        // File::open は、読み取りだけで開く（無ければ失敗して、作らない）。flock 系のロックは、読み取りで開いたファイルでも取れる。
        Lock::Shared => File::open(path),
    }
}

// ロックの種類に合わせて、待たずに試す。
fn try_lock(file: &File, lock: &Lock) -> Result<(), TryLockError> {
    // match は、Lock の形ごとに別の処理をする。try_lock は排他（他は誰も持てない）、try_lock_shared は共有（他の共有とは同時に持てる）。どちらも待たずに、取れなければ WouldBlock を返す。
    match lock {
        Lock::Exclusive => file.try_lock(),
        Lock::Shared => file.try_lock_shared(),
    }
}

#[cfg(test)]
mod tests {
    // テストでは、本物の一時フォルダに作って確かめる。
    use super::{FsReader, FsStore, FsViewer};
    use crate::test_dir::TestDir;
    use paint_usecase::Image;
    use paint_usecase::error::Error;
    use paint_usecase::init::init;
    use paint_usecase::record::{NewBlob, record};
    use paint_usecase::store::{ImageRef, LogLine, Project, ProjectReader, Store};
    use paint_usecase::view::{ViewInfo, ViewRequest, ViewSink};
    use paint_usecase::{Bbox, Sampling, ViewPlan};
    use std::fs::{self, File, OpenOptions};
    use std::io::Write;
    use std::time::{Duration, SystemTime};

    // テストで使う Project の見本。"a".repeat(64) は、a を64個並べた文字（16 進のハッシュの形）。
    fn project() -> Project {
        Project {
            checkpoints: Vec::new(),
            image: ImageRef {
                blob: "a".repeat(64),
                height: 1,
                width: 1,
            },
            last_seq: 1,
            next_region: 1,
            project_revision: 1,
            regions: Vec::new(),
        }
    }

    #[test]
    fn 作ると_paint_の下に_blobs_と_lock_ができる() {
        let dir = TestDir::new("fs_store_create");

        // _store は使わないが、持っている間だけロックが続く。先頭の _ は「使わない」印。
        let mut store = FsStore::create(dir.path()).expect("作れる");
        store.commit().expect("確定できる");

        assert!(dir.path().join(".paint/blobs").is_dir());
        assert!(dir.path().join(".paint/lock").is_file());
    }

    #[test]
    fn すでに_paint_があれば競合になり中身は変わらない() {
        let dir = TestDir::new("fs_store_exists");
        let mut first = FsStore::create(dir.path()).expect("作れる");
        first.commit().expect("確定できる");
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
        let mut store = FsStore::create(dir.path()).expect("作れる");
        store.commit().expect("確定できる");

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
        store.commit().expect("確定できる");

        let bytes = fs::read(dir.path().join(".paint/blobs").join(&hash)).expect("読める");
        assert_eq!(bytes, [1, 2, 3, 4]);
    }

    #[test]
    fn 同じ名前の_blob_を2回書いても失敗せず中身は変わらない() {
        let dir = TestDir::new("fs_store_blob_twice");
        let mut store = FsStore::create(dir.path()).expect("作れる");
        let hash = "d".repeat(64);

        // patch external は、外部の画像と結果が同じ画素のとき、同じ名前を 2 回書く。2 回目も成功し、中身は同じ。
        // 1 回目。
        store.put_blob(&hash, &[5, 6, 7, 8]).expect("書ける");
        store
            // 2 回目（同じ名前）。上書きになるが、失敗しない。
            .put_blob(&hash, &[5, 6, 7, 8])
            .expect("もう一度書ける");
        store.commit().expect("確定できる");

        let blobs = dir.path().join(".paint/blobs");
        // 中身は変わらない。
        assert_eq!(fs::read(blobs.join(&hash)).expect("読める"), [5, 6, 7, 8]);
        // ファイルは 1 つのまま（count は数える）。
        assert_eq!(fs::read_dir(&blobs).expect("読める").count(), 1);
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
    // "A" は 16 進として読めるが、blake3 の名前は小文字なので、大文字は断る。
    fn 大文字の16進の名前の_blob_は書かない() {
        let dir = TestDir::new("fs_store_upper_blob");
        let mut store = FsStore::create(dir.path()).expect("作れる");

        let result = store.put_blob(&"A".repeat(64), &[0]);

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(!store.dir.join("blobs").join("A".repeat(64)).exists());
    }

    #[test]
    // 同じ project_dir に2つ続けて作る。名前に連番が付くので、後から作っても先の一時フォルダを消さない。
    fn 同じプロセスで並べて作っても先の作業中フォルダを消さない() {
        let dir = TestDir::new("fs_store_two_creates");
        let mut first = FsStore::create(dir.path()).expect("作れる");
        first.put_blob(&"c".repeat(64), &[9]).expect("書ける");

        let mut second = FsStore::create(dir.path()).expect("並べて作れる");

        assert_eq!(temp_dirs(&dir).len(), 2);
        assert_eq!(
            fs::read(first.dir.join("blobs").join("c".repeat(64))).expect("残っている"),
            [9]
        );
        first.commit().expect("先のほうは確定できる");
        assert!(matches!(second.commit(), Err(Error::Conflict(_))));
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
        store.commit().expect("確定できる");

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
        store.commit().expect("確定できる");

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
        store.commit().expect("確定できる");
        drop(store);

        let reopened = FsStore::open(dir.path()).expect("開ける");

        assert_eq!(reopened.read_project(), Ok(project()));
        assert_eq!(reopened.read_blob(&hash, 4), Ok(vec![9, 8, 7, 6]));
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
        // holder は、ロックを持ち続けるために変数に入れておく（確定して .paint にしてから、別の手で開く）。
        let mut holder = FsStore::create(dir.path()).expect("作れる");
        holder.commit().expect("確定できる");

        let result = FsStore::open(dir.path());

        assert!(matches!(result, Err(Error::Conflict(_))));
    }

    // 確定した .paint を作って、ロックを外した状態（drop のあと）で返す。
    fn committed(dir: &TestDir) {
        let mut store = FsStore::create(dir.path()).expect("作れる");
        store.write_project(&project()).expect("書ける");
        store.commit().expect("確定できる");
    }

    #[test]
    // first と second は、どちらも共有ロックを持つ。共有どうしは、同時に持てる。
    fn 読み取り用には同時にいくつでも開けて同じ中身が読める() {
        let dir = TestDir::new("fs_reader_shared");
        committed(&dir);

        let first = FsReader::open(dir.path()).expect("開ける");
        let second = FsReader::open(dir.path()).expect("同時にも開ける");

        assert_eq!(first.read_project(), Ok(project()));
        assert_eq!(second.read_project(), Ok(project()));
    }

    #[test]
    fn 読み取り用に開いている間は書き込み用に開けず競合になる() {
        let dir = TestDir::new("fs_reader_blocks_writer");
        committed(&dir);
        // reader を持っている間は共有ロックが続く。drop(reader) で外れる。
        let reader = FsReader::open(dir.path()).expect("開ける");

        let result = FsStore::open(dir.path());

        assert!(matches!(result, Err(Error::Conflict(_))));
        drop(reader);
        assert!(FsStore::open(dir.path()).is_ok());
    }

    #[test]
    fn 書き込み用に開いている間は読み取り用に開けず競合になる() {
        let dir = TestDir::new("fs_reader_blocked_by_writer");
        committed(&dir);
        // writer を持っている間は排他ロックが続く。
        let writer = FsStore::open(dir.path()).expect("開ける");

        let result = FsReader::open(dir.path());

        assert!(matches!(result, Err(Error::Conflict(_))));
        drop(writer);
        assert!(FsReader::open(dir.path()).is_ok());
    }

    #[test]
    // assert_eq!(a, b) は a と b が等しいか。viewer.read_project() の戻り値は Result で、Ok(project()) と比べる。drop(writer) は、writer をここで捨てて（排他ロックを外して）、持っている間だけ読めたことを確かめる。
    // paint serve の閲覧は、書く paint の排他ロックに参加しない。書く側が持っている間も、同じ project.json を読める。
    fn 閲覧用は書き込み用が排他ロックを持っている間も開けて読める() {
        let dir = TestDir::new("fs_viewer_while_writer");
        committed(&dir);
        let writer = FsStore::open(dir.path()).expect("開ける");

        let viewer = FsViewer::open(dir.path()).expect("書いている間も開ける");

        assert_eq!(viewer.read_project(), Ok(project()));
        drop(writer);
    }

    #[test]
    fn 閲覧用に開いている間も書き込み用に開ける() {
        let dir = TestDir::new("fs_viewer_not_blocking");
        committed(&dir);
        let viewer = FsViewer::open(dir.path()).expect("開ける");

        let writer = FsStore::open(dir.path());

        assert!(writer.is_ok());
        assert_eq!(viewer.read_project(), Ok(project()));
    }

    #[test]
    fn paint_が無ければ閲覧用にも開けず対象なしになる() {
        let dir = TestDir::new("fs_viewer_missing");

        let result = FsViewer::open(dir.path());

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    // .paint はあるが lock だけ消えた状態。読み取り用は、書く側のように作り直さず、失敗する（読むだけの paint が .paint の中を書き換えない）。
    fn lock_が無ければ読み取り用は作らずに対象なしで失敗する() {
        let dir = TestDir::new("fs_reader_no_lock");
        committed(&dir);
        fs::remove_file(dir.path().join(".paint/lock")).expect("消せる");

        let result = FsReader::open(dir.path());

        assert!(matches!(result, Err(Error::NotFound(_))));
        assert!(!dir.path().join(".paint/lock").exists());
    }

    #[test]
    fn paint_が無ければ読み取り用にも開けず対象なしになる() {
        let dir = TestDir::new("fs_reader_missing");

        let result = FsReader::open(dir.path());

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    // init で作ったあと、書く側で開き直して、record で2つ目の操作を足す。ログは「ヘッダ・init・足した操作」の3行になり、project.json の last_seq は 2 になる。
    fn 記録した操作はログの末尾に通し番号つきで足され_last_seq_が進む() {
        let dir = TestDir::new("fs_store_record");
        let mut created = FsStore::create(dir.path()).expect("作れる");
        let first = init(&mut created, "0.1.0", &one_pixel()).expect("作れる");
        drop(created);
        let mut store = FsStore::open(dir.path()).expect("開ける");
        let hash = "9".repeat(64);
        let image = ImageRef {
            blob: hash.clone(),
            ..first.image.clone()
        };
        let blobs = [NewBlob {
            hash: &hash,
            pixels: &[4, 3, 2, 1],
        }];

        let second = record(&mut store, &first, &blobs, image.clone(), |seq| {
            LogLine::Init {
                image: image.clone(),
                seq,
            }
        })
        .expect("記録できる");
        drop(store);

        let log = fs::read_to_string(dir.path().join(".paint/log.ndjson")).expect("読める");
        assert_eq!(log.lines().count(), 3);
        assert!(log.lines().last().expect("行がある").contains("\"seq\":2"));
        assert_eq!(second.last_seq, 2);
        let reader = FsReader::open(dir.path()).expect("開ける");
        assert_eq!(reader.read_project(), Ok(second));
        assert_eq!(reader.read_blob(&hash, 4), Ok(vec![4, 3, 2, 1]));
    }

    // log.ndjson の内容を、行のベクタにして読む。
    fn log_lines(dir: &TestDir) -> Vec<String> {
        fs::read_to_string(dir.path().join(".paint/log.ndjson"))
            .unwrap_or_else(|error| panic!("読めません: {error}"))
            .lines()
            .map(str::to_string)
            .collect()
    }

    // init で作って確定し、ロックを外した状態にする。返すのは init が返した Project。
    fn initialized(dir: &TestDir) -> Project {
        let mut store = FsStore::create(dir.path()).expect("作れる");
        init(&mut store, "0.1.0", &one_pixel()).expect("作れる")
    }

    // view の記録の中身は何でもよい（保存の動きだけを見る）。
    fn view_info() -> ViewInfo {
        let src = Bbox {
            h: 1,
            w: 1,
            x: 0,
            y: 0,
        };
        ViewInfo {
            blob: "abc".to_string(),
            plan: ViewPlan {
                out_h: 1,
                out_w: 1,
                scale_x: 1.0,
                scale_y: 1.0,
                src,
            },
            project_revision: 1,
            request: ViewRequest {
                bbox: src,
                context_pad: 0,
                max_side: 1092,
                sampling: Sampling::Nearest,
                scale: 1.0,
            },
        }
    }

    #[test]
    // 読む側（共有ロック）で開いたまま、2つが同時に記録できる。project.json・log.ndjson・blobs は 1 バイトも変わらず、書くのは views の中だけ。
    fn 読み取り用に開いたまま_view_を記録してもプロジェクトは変わらない() {
        let dir = TestDir::new("fs_reader_view");
        initialized(&dir);
        let before = (
            fs::read(dir.path().join(".paint/project.json")).expect("読める"),
            fs::read(dir.path().join(".paint/log.ndjson")).expect("読める"),
        );
        let first = FsReader::open(dir.path()).expect("開ける");
        let second = FsReader::open(dir.path()).expect("同時にも開ける");

        let a = first.save_view(b"a", &view_info()).expect("書ける");
        let b = second.save_view(b"b", &view_info()).expect("書ける");

        assert_ne!(a, b);
        assert_eq!(
            fs::read(dir.path().join(".paint/project.json")).expect("読める"),
            before.0
        );
        assert_eq!(
            fs::read(dir.path().join(".paint/log.ndjson")).expect("読める"),
            before.1
        );
        let mut top: Vec<String> = fs::read_dir(dir.path().join(".paint"))
            .expect("読める")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        top.sort();
        assert_eq!(
            top,
            ["blobs", "lock", "log.ndjson", "project.json", "views"]
        );
        assert!(dir.path().join(format!(".paint/views/{a}.json")).is_file());
    }

    #[test]
    // 開いたあとで log.ndjson を消す。追記は、作り直さずに NotFound（終了コード3）で止まる。
    fn 開いたあとログが消えていたら追記は作らずに対象なしで止まる() {
        let dir = TestDir::new("fs_append_no_create");
        initialized(&dir);
        let mut store = FsStore::open(dir.path()).expect("開ける");
        fs::remove_file(dir.path().join(".paint/log.ndjson")).expect("消せる");

        let result = store.append_log(&LogLine::Init {
            image: project().image,
            seq: 2,
        });

        assert!(matches!(result, Err(Error::NotFound(_))));
        assert!(!dir.path().join(".paint/log.ndjson").exists());
    }

    #[test]
    // create だけで開いた（まだ commit していない）FsStore は、組み立て中。ログを作ってよい。
    fn 組み立て中はログが無ければ作って追記する() {
        let dir = TestDir::new("fs_append_create");
        let mut store = FsStore::create(dir.path()).expect("作れる");

        store
            .append_log(&LogLine::Init {
                image: project().image,
                seq: 1,
            })
            .expect("追記できる");

        assert!(store.dir.join("log.ndjson").is_file());
    }

    // 完全な余分な行（seq=2）と、改行なしの半端な行を、確定済みの末尾に残した状態にする。
    // crashed は、書き途中で止まった paint の代わり。append_log だけして project.json を更新しないまま drop する。OpenOptions の append(true) で、改行のない半端な行を末尾に足す。
    fn leave_unconfirmed(dir: &TestDir, first: &Project) {
        let mut crashed = FsStore::open(dir.path()).expect("開ける");
        let orphan = LogLine::Init {
            image: first.image.clone(),
            seq: 2,
        };
        crashed.append_log(&orphan).expect("追記できる");
        drop(crashed);
        let mut log = OpenOptions::new()
            .append(true)
            .open(dir.path().join(".paint/log.ndjson"))
            .expect("開ける");
        log.write_all(b"{\"type\":\"op\",\"seq\":3,\"op")
            .expect("書ける");
    }

    #[test]
    // header と seq=1 の2行だけが残り、ファイルは改行で終わる。
    fn 切り詰めると_last_seq_より後ろの行と改行なしの半端な行がなくなる() {
        let dir = TestDir::new("fs_recover_truncate");
        let first = initialized(&dir);
        leave_unconfirmed(&dir, &first);
        let mut store = FsStore::open(dir.path()).expect("開ける");

        store
            .discard_unconfirmed(first.last_seq)
            .expect("切り詰められる");

        assert_eq!(log_lines(&dir).len(), 2);
        let text = fs::read_to_string(dir.path().join(".paint/log.ndjson")).expect("読める");
        assert!(text.ends_with('\n'));
    }

    #[test]
    // 切り詰めは、record が呼ぶ discard_unconfirmed だけが行う。open しただけでは、4行（header・seq1・seq2・半端な行）のまま。
    fn 開くだけではログを切り詰めない() {
        let dir = TestDir::new("fs_recover_open_only");
        let first = initialized(&dir);
        leave_unconfirmed(&dir, &first);

        let _store = FsStore::open(dir.path()).expect("開ける");

        assert_eq!(log_lines(&dir).len(), 4);
    }

    #[test]
    // record が最初に切り詰めるので、seq=2 は新しい操作の番号として足され、重ならない。半端な行も残らず、全部が JSON として読める。.map(...).collect() で、各行の seq（無ければ None）を並べる。
    fn 余分な行を残しても_record_のあとに通し番号は重ならず全部の行が_json_になる() {
        let dir = TestDir::new("fs_recover_record");
        let first = initialized(&dir);
        leave_unconfirmed(&dir, &first);
        let mut store = FsStore::open(dir.path()).expect("開ける");
        let image = first.image.clone();

        record(&mut store, &first, &[], image.clone(), |seq| {
            LogLine::Init { image, seq }
        })
        .expect("記録できる");
        drop(store);

        let lines = log_lines(&dir);
        assert_eq!(lines.len(), 3);
        let seqs: Vec<Option<u64>> = lines
            .iter()
            .map(|line| {
                serde_json::from_str::<serde_json::Value>(line)
                    .unwrap_or_else(|error| panic!("JSON でない行: {line} {error}"))["seq"]
                    .as_u64()
            })
            .collect();
        assert_eq!(seqs, [None, Some(1), Some(2)]);
    }

    // log.ndjson を、外のファイル（outside）へのリンクに置き換える。外のファイルには、切り詰め対象になる未確定の行（seq=2）を入れておく。
    fn link_log_to_outside(dir: &TestDir) -> (std::path::PathBuf, Vec<u8>) {
        let outside = dir.path().join("outside.ndjson");
        let content = b"{\"type\":\"header\"}\n{\"seq\":1}\n{\"seq\":2}\n".to_vec();
        fs::write(&outside, &content).unwrap_or_else(|error| panic!("書けません: {error}"));
        let log = dir.path().join(".paint/log.ndjson");
        fs::remove_file(&log).unwrap_or_else(|error| panic!("消せません: {error}"));
        std::os::unix::fs::symlink(&outside, &log)
            .unwrap_or_else(|error| panic!("リンクを作れません: {error}"));
        (outside, content)
    }

    #[cfg(unix)]
    #[test]
    // 外のファイルは変わらない（切り詰められない）ことを、中身の比較で確かめる。
    fn ログがリンクなら切り詰めず内部エラーで外のファイルは変わらない() {
        let dir = TestDir::new("fs_log_link_truncate");
        let first = initialized(&dir);
        let (outside, content) = link_log_to_outside(&dir);
        let mut store = FsStore::open(dir.path()).expect("開ける");

        let result = store.discard_unconfirmed(first.last_seq);

        assert!(matches!(&result, Err(Error::Internal(m)) if m.contains("リンク")));
        assert_eq!(fs::read(outside).expect("読める"), content);
    }

    #[cfg(unix)]
    #[test]
    // 追記が外のファイルに足されない。
    fn ログがリンクなら追記せず内部エラーで外のファイルは変わらない() {
        let dir = TestDir::new("fs_log_link_append");
        let first = initialized(&dir);
        let (outside, content) = link_log_to_outside(&dir);
        let mut store = FsStore::open(dir.path()).expect("開ける");

        let result = store.append_log(&LogLine::Init {
            image: first.image,
            seq: 2,
        });

        assert!(matches!(&result, Err(Error::Internal(m)) if m.contains("リンク")));
        assert_eq!(fs::read(outside).expect("読める"), content);
    }

    #[test]
    // 確定範囲（header と seq=1 の間）に JSON でない行を入れる。record は切り詰めの段で内部エラーになり、何も書かない（ログは入れた内容のまま）。
    fn 確定範囲に壊れた行があれば_record_は内部エラーでログは変わらない() {
        let dir = TestDir::new("fs_record_broken_log");
        let first = initialized(&dir);
        let path = dir.path().join(".paint/log.ndjson");
        let broken = format!("{}\nnot json\n{}\n", log_lines(&dir)[0], log_lines(&dir)[1]);
        fs::write(&path, &broken).expect("書ける");
        let mut store = FsStore::open(dir.path()).expect("開ける");
        let image = first.image.clone();

        let result = record(&mut store, &first, &[], image.clone(), |seq| {
            LogLine::Init { image, seq }
        });
        drop(store);

        assert!(matches!(result, Err(Error::Internal(_))));
        assert_eq!(fs::read_to_string(&path).expect("読める"), broken);
    }

    #[test]
    fn 読み取り用に開いてもログは切り詰めない() {
        let dir = TestDir::new("fs_recover_reader");
        let first = initialized(&dir);
        leave_unconfirmed(&dir, &first);

        let _reader = FsReader::open(dir.path()).expect("開ける");

        assert_eq!(log_lines(&dir).len(), 4);
    }

    #[test]
    // 切り詰めの時点で止まるので、record は blob も書かない。
    fn 確定した操作があるのにログが無ければ切り詰めの時点で対象なしになる() {
        let dir = TestDir::new("fs_recover_missing_log");
        let first = initialized(&dir);
        fs::remove_file(dir.path().join(".paint/log.ndjson")).expect("消せる");
        let mut store = FsStore::open(dir.path()).expect("開ける");

        let result = store.discard_unconfirmed(first.last_seq);

        assert!(matches!(result, Err(Error::NotFound(_))));
        assert!(!dir.path().join(".paint/log.ndjson").exists());
    }

    #[test]
    // last_seq が 0 のときは、今までどおり何もしない。
    fn 確定した操作が無ければログが無くても切り詰めは何もせず終わる() {
        let dir = TestDir::new("fs_recover_missing_log_empty");
        committed(&dir);
        let mut store = FsStore::open(dir.path()).expect("開ける");

        assert_eq!(store.discard_unconfirmed(0), Ok(()));
    }

    #[test]
    fn ログが無くても書く側で開ける() {
        let dir = TestDir::new("fs_recover_no_log");
        committed(&dir);

        assert!(FsStore::open(dir.path()).is_ok());
    }

    // 一時フォルダ（blobs と lock つき）を置く。age_secs 秒前に作られた lock にする。
    // set_modified で、lock の時刻を過去に変える（古い一時フォルダの代わり）。
    fn place_temp(dir: &TestDir, name: &str, age_secs: u64) -> std::path::PathBuf {
        let path = dir.path().join(name);
        fs::create_dir_all(path.join("blobs"))
            .unwrap_or_else(|error| panic!("作れません: {error}"));
        let lock =
            File::create(path.join("lock")).unwrap_or_else(|error| panic!("作れません: {error}"));
        let past = SystemTime::now() - Duration::from_secs(age_secs);
        lock.set_modified(past)
            .unwrap_or_else(|error| panic!("時刻を変えられません: {error}"));
        path
    }

    #[test]
    fn 持ち主がいなくて古い一時フォルダは作るときに掃除される() {
        let dir = TestDir::new("fs_stale_clean");
        let orphan = place_temp(&dir, ".paint.tmp-99999-0", 3600);

        let _store = FsStore::create(dir.path()).expect("作れる");

        assert!(!orphan.exists());
    }

    #[cfg(unix)]
    #[test]
    // lock の権限を 0o444（読むだけ）にして、書き込みで開けなくする。開けないときは、持ち主の有無が分からないので触らない。
    fn 書き込みで開けない_lock_の一時フォルダは古くても触らない() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TestDir::new("fs_stale_readonly_lock");
        let readonly = place_temp(&dir, ".paint.tmp-99999-2", 3600);
        fs::set_permissions(readonly.join("lock"), fs::Permissions::from_mode(0o444))
            .expect("権限を変えられる");

        let _store = FsStore::create(dir.path()).expect("作れる");

        assert!(readonly.join("blobs").is_dir());
    }

    #[test]
    // holder がロックを持つ間は、持ち主がいるのと同じ。
    fn 別の手がロックを持っている一時フォルダは古くても消さない() {
        let dir = TestDir::new("fs_stale_alive");
        let alive = place_temp(&dir, ".paint.tmp-99999-1", 3600);
        let holder = File::open(alive.join("lock")).expect("開ける");
        holder.try_lock().expect("ロックを取れる");

        let _store = FsStore::create(dir.path()).expect("作れる");

        assert!(alive.join("blobs").is_dir());
    }

    #[test]
    // 作業中の first の lock が古い時刻でも、first がロックを持っているので、second は消せない。
    fn 同じプロセスで作業中の一時フォルダは古い印でも消さない() {
        let dir = TestDir::new("fs_stale_working");
        let first = FsStore::create(dir.path()).expect("作れる");
        let lock = File::open(first.dir.join("lock")).expect("開ける");
        lock.set_modified(SystemTime::now() - Duration::from_secs(3600))
            .expect("時刻を変えられる");

        let _second = FsStore::create(dir.path()).expect("並べて作れる");

        assert!(first.dir.join("blobs").is_dir());
    }

    #[test]
    // age 0 秒＝作ったばかり。持ち主が lock を取る前かもしれないので、触らない。
    fn 作ったばかりの一時フォルダは持ち主がいなくても消さない() {
        let dir = TestDir::new("fs_stale_fresh");
        let fresh = place_temp(&dir, ".paint.tmp-99999-2", 0);

        let _store = FsStore::create(dir.path()).expect("作れる");

        assert!(fresh.join("blobs").is_dir());
    }

    #[test]
    // lock の時刻が未来（時計が戻った、など）。経過時間が出せないので古いとは言わず、消さない。
    fn ロックの時刻が未来の一時フォルダは消さない() {
        let dir = TestDir::new("fs_stale_future");
        let future = place_temp(&dir, ".paint.tmp-99999-4", 0);
        let lock = File::options()
            .write(true)
            .open(future.join("lock"))
            .expect("開ける");
        lock.set_modified(SystemTime::now() + Duration::from_secs(3600))
            .expect("時刻を変えられる");

        let _store = FsStore::create(dir.path()).expect("作れる");

        assert!(future.join("blobs").is_dir());
    }

    #[test]
    // lock を作る前に落ちたフォルダ。フォルダ自体が古く、lock も無いので、掃除される。
    fn ロックが無くてフォルダ自体が古い一時フォルダは作るときに掃除される() {
        let dir = TestDir::new("fs_stale_no_lock_old");
        let path = dir.path().join(".paint.tmp-99999-5");
        fs::create_dir_all(path.join("blobs")).expect("作れる");
        File::open(&path)
            .expect("開ける")
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .expect("時刻を変えられる");

        let _store = FsStore::create(dir.path()).expect("作れる");

        assert!(!path.exists());
    }

    #[test]
    // フォルダだけで lock が無く、フォルダ自体も新しい。作っている途中かもしれないので、残る。
    fn ロックがまだ無い新しい一時フォルダは触らない() {
        let dir = TestDir::new("fs_stale_no_lock");
        let path = dir.path().join(".paint.tmp-99999-3");
        fs::create_dir_all(path.join("blobs")).expect("作れる");

        let _store = FsStore::create(dir.path()).expect("作れる");

        assert!(path.join("blobs").is_dir());
        assert!(!path.join("lock").exists());
    }

    #[test]
    fn 一時フォルダに見えない名前とファイルは消さない() {
        let dir = TestDir::new("fs_stale_other");
        let similar = place_temp(&dir, ".paint.tmpx", 3600);
        let plain = dir.path().join(".paint.tmp-file");
        fs::write(&plain, b"x").expect("書ける");

        let _store = FsStore::create(dir.path()).expect("作れる");

        assert!(similar.join("blobs").is_dir());
        assert!(plain.is_file());
    }

    #[test]
    fn 無い_blob_を読むと対象なしになる() {
        let dir = TestDir::new("fs_store_blob_missing");
        let store = FsStore::create(dir.path()).expect("作れる");

        let result = store.read_blob(&"d".repeat(64), 4);

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn ハッシュでない名前の_blob_は読まない() {
        let dir = TestDir::new("fs_store_blob_bad_name");
        let store = FsStore::create(dir.path()).expect("作れる");

        let result = store.read_blob("../project.json", 4);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    // dir の中にある一時フォルダ（.paint.tmp-...）の一覧。
    fn temp_dirs(dir: &TestDir) -> Vec<String> {
        fs::read_dir(dir.path())
            .unwrap_or_else(|error| panic!("読めません: {error}"))
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".paint.tmp-"))
            .collect()
    }

    // 1×1 画素の画像。init の入力に使う。
    fn one_pixel() -> Image {
        Image::new(1, 1, vec![1, 2, 3, 4]).expect("長さは合っている")
    }

    #[test]
    // 確定の前は .paint が無く、一時フォルダにだけある。commit のあとは .paint になり、一時フォルダは無くなる。
    fn 確定するまでは_paint_は無く一時フォルダにだけ書かれる() {
        let dir = TestDir::new("fs_store_pending");
        let mut store = FsStore::create(dir.path()).expect("作れる");

        store.put_blob(&"e".repeat(64), &[0]).expect("書ける");

        assert!(!dir.path().join(".paint").exists());
        assert!(store.dir.join("blobs").is_dir());
        assert_eq!(temp_dirs(&dir).len(), 1);
        store.commit().expect("確定できる");
        assert!(dir.path().join(".paint/blobs").is_dir());
        assert!(temp_dirs(&dir).is_empty());
    }

    #[test]
    fn 確定せずに捨てると_paint_も一時フォルダも残らない() {
        let dir = TestDir::new("fs_store_discard");
        let mut store = FsStore::create(dir.path()).expect("作れる");
        store.put_blob(&"e".repeat(64), &[0]).expect("書ける");

        drop(store);

        assert!(!dir.path().join(".paint").exists());
        assert!(temp_dirs(&dir).is_empty());
    }

    #[test]
    // log.ndjson の場所にフォルダを置いて、追記を失敗させる。失敗した init のあとに .paint が残らず、もう一度 init できることを見る。
    fn ログの追記に失敗した_init_は_paint_を残さずやり直せる() {
        let dir = TestDir::new("fs_store_log_fail");
        let mut store = FsStore::create(dir.path()).expect("作れる");
        fs::create_dir(store.dir.join("log.ndjson")).expect("追記できないように置く");

        let result = init(&mut store, "0.1.0", &one_pixel());
        drop(store);

        assert!(result.is_err());
        assert!(!dir.path().join(".paint").exists());
        let mut again = FsStore::create(dir.path()).expect("やり直せる");
        init(&mut again, "0.1.0", &one_pixel()).expect("やり直しで作れる");
        assert!(dir.path().join(".paint/project.json").is_file());
    }

    #[test]
    // project.json の場所にフォルダを置くと、rename が失敗する（最後の書き込みでの失敗）。
    fn プロジェクトの書き込みに失敗した_init_は_paint_を残さずやり直せる() {
        let dir = TestDir::new("fs_store_project_fail");
        let mut store = FsStore::create(dir.path()).expect("作れる");
        fs::create_dir(store.dir.join("project.json")).expect("書けないように置く");

        let result = init(&mut store, "0.1.0", &one_pixel());
        drop(store);

        assert!(result.is_err());
        assert!(!dir.path().join(".paint").exists());
        assert!(temp_dirs(&dir).is_empty());
        let mut again = FsStore::create(dir.path()).expect("やり直せる");
        init(&mut again, "0.1.0", &one_pixel()).expect("やり直しで作れる");
    }

    #[test]
    // 確定の前に、別の手が中身のある .paint を作った。rename は空でない相手には失敗するので、競合になる。
    fn 確定の前に別の_paint_ができていたら競合になり一時フォルダも残らない() {
        let dir = TestDir::new("fs_store_commit_conflict");
        let mut store = FsStore::create(dir.path()).expect("作れる");
        fs::create_dir(dir.path().join(".paint")).expect("作れる");
        fs::write(dir.path().join(".paint/other"), b"x").expect("書ける");

        let result = store.commit();
        drop(store);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(dir.path().join(".paint/other").is_file());
        assert!(temp_dirs(&dir).is_empty());
    }

    #[cfg(unix)]
    #[test]
    // 外のファイルは、長さも中身も正しい blob のように見える。リンクを許していれば読めてしまうが、断られる。
    fn 外のファイルを指すリンクの_blob_は読まずにハッシュ不一致になる() {
        let dir = TestDir::new("fs_store_blob_link");
        let hash = "f".repeat(64);
        let store = FsStore::create(dir.path()).expect("作れる");
        let outside = dir.path().join("outside");
        fs::write(&outside, [1, 2, 3, 4]).expect("書ける");
        std::os::unix::fs::symlink(&outside, store.dir.join("blobs").join(&hash))
            .expect("リンクを作れる");

        let result = store.read_blob(&hash, 4);

        assert!(matches!(&result, Err(Error::HashMismatch(m)) if m.contains("リンク")));
    }

    #[test]
    fn 通常のファイルでない_blob_は読まずにハッシュ不一致になる() {
        let dir = TestDir::new("fs_store_blob_dir");
        let hash = "f".repeat(64);
        let store = FsStore::create(dir.path()).expect("作れる");
        fs::create_dir(store.dir.join("blobs").join(&hash)).expect("作れる");

        let result = store.read_blob(&hash, 4);

        assert!(matches!(result, Err(Error::HashMismatch(_))));
    }

    #[test]
    // 穴あきファイルで、4 バイトのはずの blob を 1 GiB にする。上限つきで読むので、中身は読まれずに断られる。
    fn 長さが大きく違う_blob_は読まずにハッシュ不一致になる() {
        let dir = TestDir::new("fs_store_blob_huge");
        let hash = "f".repeat(64);
        let store = FsStore::create(dir.path()).expect("作れる");
        let file = File::create(store.dir.join("blobs").join(&hash)).expect("作れる");
        file.set_len(1 << 30).expect("伸ばせる");

        let result = store.read_blob(&hash, 4);

        assert!(matches!(&result, Err(Error::HashMismatch(m)) if m.contains("大きすぎ")));
    }

    #[test]
    // 4 バイトの blob に、8 と 3 の長さを求める。どちらも合わないので断られ、4 なら読める。
    fn 長さが合わない_blob_は読まずにハッシュ不一致になる() {
        let dir = TestDir::new("fs_store_blob_len");
        let hash = "f".repeat(64);
        let mut store = FsStore::create(dir.path()).expect("作れる");
        store.put_blob(&hash, &[1, 2, 3, 4]).expect("書ける");

        let longer = store.read_blob(&hash, 8);
        let shorter = store.read_blob(&hash, 3);

        assert!(matches!(longer, Err(Error::HashMismatch(_))));
        assert!(matches!(shorter, Err(Error::HashMismatch(_))));
        assert_eq!(store.read_blob(&hash, 4), Ok(vec![1, 2, 3, 4]));
    }
}
