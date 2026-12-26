use paint_usecase::error::Error;
// self は、fs 自身（fs::read のように使う）を { } の中で一緒に読み込む。File はファイルを表す型。
// std::io は入出力の部品。Write は write_all を使うための trait。
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
// Path は借りたパス、PathBuf は持ち主のあるパス（&str と String の関係と同じ）。
use std::path::{Path, PathBuf};
// process::id() は、いま動いているプログラムの番号。AtomicU64 は、複数の場所から同時に足しても数がずれない整数。Ordering は、その足し方の約束（Relaxed は順番を気にしない）。
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};

// 一時ファイルの名前に入れる連番。static は、プログラムが動いている間ずっとある値。
static NEXT_SERIAL: AtomicU64 = AtomicU64::new(0);

// 戻り値を捨てると警告（error.rs で説明済み）。
#[must_use]
/// 入出力の失敗を、paint の Error にする。ファイルが無いなら NotFound（終了コード3）、それ以外は Internal（終了コード1）。
// io::Error は標準ライブラリの入出力の失敗。context は「何をしていて失敗したか」の説明。
pub fn io_error(context: &str, error: &io::Error) -> Error {
    // format! は文字列を組み立てるマクロ。{名前} は同じ名前の変数を埋める。
    let message = format!("{context}: {error}");
    // .kind() は失敗の種類。ErrorKind は種類が増えることがあるので、match の _ は使わず == で1つだけ比べる。
    if error.kind() == io::ErrorKind::NotFound {
        return Error::NotFound(message);
    }
    Error::Internal(message)
}

/// ファイルの中身を全部読む。
/// # Errors
/// ファイルが無いとき（`Error::NotFound`）、読めないとき（`Error::Internal`）。
pub fn read_file(path: &Path) -> Result<Vec<u8>, Error> {
    // fs::read はファイルを全部読んで Vec<u8> にする。map_err(|e| ...) は、失敗のときだけ Error の種類を paint のものに変える。
    // path.display() は、パスを表示できる形にする。
    fs::read(path).map_err(|error| io_error(&format!("{} を読めません", path.display()), &error))
}

/// 通常のファイルだけを、上限まで読む。大きさを先に調べて超えていれば読まずに断り、読むときも上限の次の1バイトで止める。巨大なファイルや終わりの無いものでメモリを使い切らないため。
/// # Errors
/// 上限より大きいか通常のファイルでないとき（`Error::InvalidInput`）、ファイルが無いとき（`Error::NotFound`）、読めないとき。
pub fn read_file_limited(path: &Path, max_len: u64) -> Result<Vec<u8>, Error> {
    let context = format!("{} を調べられません", path.display());
    // fs::metadata は、ファイルの情報（大きさや種類）。中身は読まない（FIFO のような読むと止まるものも開かない）。
    let meta = fs::metadata(path).map_err(|error| io_error(&context, &error))?;
    // is_file は通常のファイルかどうか。/dev/zero のような終わりの無いものや、フォルダは、ここで断る。
    if !meta.is_file() {
        return Err(Error::InvalidInput(format!(
            "{} は通常のファイルではありません",
            path.display()
        )));
    }
    if meta.len() > max_len {
        return Err(too_big(path, meta.len(), max_len));
    }
    // 調べたあとに大きくなったファイルもあるので、読むときにも上限をかける（read_up_to）。u64::try_from は、数の型を変える（入らなければ Err）。
    let file = File::open(path)
        .map_err(|error| io_error(&format!("{} を読めません", path.display()), &error))?;
    let bytes = read_up_to(file, max_len)
        .map_err(|error| io_error(&format!("{} を読めません", path.display()), &error))?;
    let read_len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if read_len > max_len {
        return Err(too_big(path, read_len, max_len));
    }
    Ok(bytes)
}

// 上限より大きいときの失敗を作る。
fn too_big(path: &Path, len: u64, max_len: u64) -> Error {
    Error::InvalidInput(format!(
        "{} が大きすぎます（{len} バイト以上、上限 {max_len} バイト）",
        path.display()
    ))
}

// 上限の次の1バイトまで読んで止まる。調べたあとで大きくなったファイルでも、メモリを使い切らない。
fn read_up_to(reader: impl Read, max_len: u64) -> io::Result<Vec<u8>> {
    // Read::take(n) は、最大 n バイトで終わる読み手にする。上限ちょうどと超過を区別するため、1バイト多く読む。saturating_add は、あふれたら最大値で止まる足し算。
    let mut bytes = Vec::new();
    reader
        .take(max_len.saturating_add(1))
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// path に書いたとき、dir の中に入るか。.. や相対パスを通した本当の場所で比べる（canonicalize）。
// canonicalize は、.. やシンボリックリンクをたどった、本当の絶対パスにする。フォルダが無ければ失敗する。
// 失敗したとき（出力先のフォルダが無いなど）は、「中ではない」とする。そのあとの書き込みが、対象なし（3）で止まる。
pub fn is_inside(path: &Path, dir: &Path) -> bool {
    let Ok(dir) = fs::canonicalize(dir) else {
        return false;
    };
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let Ok(parent) = fs::canonicalize(parent) else {
        return false;
    };
    // starts_with は、パスが「その下か」を、フォルダ名の区切りで比べる（.paint.tmp は .paint の下とは見ない）。
    parent.starts_with(dir)
}

/// ファイルを「全部書けたときだけ」置き換える。一時ファイル（名前の最後に .tmp-プロセス番号-連番。利用者のファイルとぶつからない）に書いて、rename で名前を付け替える。
/// 書いている途中で止まっても、元のファイルは壊れない（rename は一瞬で終わる）。
/// # Errors
/// 書けなかったとき。
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let temp = temp_path(path);
    let context = format!("{} に書けません", path.display());
    // 一時ファイルは「新しく作る」。同じ名前が既にあれば失敗し、他の人のファイルを上書きも削除もしない。
    let file = create_temp(&temp).map_err(|error| io_error(&context, &error))?;

    let result = write_and_rename(file, bytes, &temp, path);
    // 失敗したときは、自分が作った一時ファイルだけを消す。成功したときは、もう無いので何もしない。
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|error| io_error(&context, &error))
}

// 一時ファイルに全部書いてディスクに同期し、path へ名前を付け替える。
fn write_and_rename(mut file: File, bytes: &[u8], temp: &Path, path: &Path) -> io::Result<()> {
    // write_all は全部書く。mut は、書き込みで file の中の位置が動くための印。
    file.write_all(bytes)?;
    // sync_all は、OS が持っている分をディスクに書き出させる（停電でも消えにくくする）。
    file.sync_all()?;
    // rename は名前を付け替える。
    fs::rename(temp, path)?;
    sync_parent(path)
}

/// path のあるフォルダを、ディスクに同期する。rename の結果（名前の付け替え）も、停電で消えにくくするため。
// Path::parent() は、ひとつ上のフォルダ。相対パス（out.png など）の上は空なので、その場合は "."（いまのフォルダ）にする。
// filter(条件) は、条件を満たさなければ None にする。unwrap_or(値) は、None のときの代わりの値。
pub fn sync_parent(path: &Path) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    File::open(parent)?.sync_all()
}

/// 一時ファイルや一時フォルダの名前に付ける、「<プロセス番号>-<連番>」。呼ぶたびに違う値になる。
#[must_use]
pub fn unique_suffix() -> String {
    // fetch_add(1) は、1 足して、足す前の値を返す。呼ぶたびに違う番号になる。
    let serial = NEXT_SERIAL.fetch_add(1, Ordering::Relaxed);
    format!("{}-{serial}", process::id())
}

// 一時ファイルの名前を作る。project.json なら project.json.tmp-<プロセス番号>-<連番>。
// プロセス番号と連番で、他のプロセスや利用者のファイル（out.png.tmp など）とぶつからないようにする。
fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".tmp-{}", unique_suffix()));
    PathBuf::from(name)
}

// 一時ファイルを新しく作る。create_new(true) は、同じ名前のファイルが既にあれば失敗する。
fn create_temp(temp: &Path) -> io::Result<File> {
    // OpenOptions は、開き方を組み立てる。write は書き込み用。
    OpenOptions::new().write(true).create_new(true).open(temp)
}

#[cfg(test)]
mod tests {
    // テストは、使う関数を上のファイルから読み込む。
    use super::{
        create_temp, io_error, is_inside, read_file, read_file_limited, read_up_to, write_atomic,
    };
    // crate:: は、このクレートの一番上から数えたパス。
    use crate::test_dir::TestDir;
    use paint_usecase::error::Error;
    use std::fs;
    use std::io;
    use std::path::Path;

    // フォルダの中で、名前に .tmp を含むものの一覧。
    fn temp_names(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap_or_else(|error| panic!("読めません: {error}"))
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp"))
            .collect()
    }

    #[test]
    fn 無いファイルを読むと対象なしになる() {
        // TestDir は、テスト用の空の一時フォルダ。変数が無くなるとき（Drop）に片付ける。名前は、テストごとに違うものにする。
        let dir = TestDir::new("fs_io_read_missing");

        let result = read_file(&dir.path().join("none.png"));

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn 権限などそれ以外の失敗は内部エラーになる() {
        // 実際の失敗を起こさず、種類だけ指定して io::Error を作る。
        let error = io::Error::from(io::ErrorKind::PermissionDenied);

        assert!(matches!(io_error("x", &error), Error::Internal(_)));
    }

    #[test]
    fn 書いたあとは中身が入り一時ファイルは残らない() {
        let dir = TestDir::new("fs_io_write_atomic");
        let path = dir.path().join("project.json");

        write_atomic(&path, b"{}").expect("書ける");

        assert_eq!(fs::read(&path).expect("読める"), b"{}");
        assert!(temp_names(dir.path()).is_empty());
    }

    #[test]
    fn 書き直すと前の中身は置き換わる() {
        let dir = TestDir::new("fs_io_overwrite");
        let path = dir.path().join("a");
        write_atomic(&path, b"old").expect("書ける");

        write_atomic(&path, b"new").expect("書ける");

        assert_eq!(fs::read(&path).expect("読める"), b"new");
    }

    #[test]
    // 名前の付け替え先に、中身のあるフォルダを置いて rename を失敗させる。一時ファイルが残らず、置いたものも壊れない。
    fn 名前の付け替えに失敗したら一時ファイルを消す() {
        let dir = TestDir::new("fs_io_rename_fail");
        let target = dir.path().join("target");
        fs::create_dir(&target).expect("作れる");
        fs::write(target.join("keep"), b"x").expect("書ける");

        let result = write_atomic(&target, b"new");

        assert!(result.is_err());
        assert!(temp_names(dir.path()).is_empty());
        assert!(target.join("keep").is_file());
    }

    #[test]
    fn 利用者の_tmp_ファイルは書いても失敗しても上書きも削除もされない() {
        let dir = TestDir::new("fs_io_user_tmp");
        let path = dir.path().join("out.png");
        let mine = dir.path().join("out.png.tmp");
        fs::write(&mine, b"mine").expect("書ける");
        let target = dir.path().join("target");
        fs::create_dir(&target).expect("作れる");
        fs::write(target.join("keep"), b"x").expect("書ける");
        fs::write(dir.path().join("target.tmp"), b"mine2").expect("書ける");

        write_atomic(&path, b"png").expect("書ける");
        let failed = write_atomic(&target, b"new");

        assert!(failed.is_err());
        assert_eq!(fs::read(&path).expect("読める"), b"png");
        assert_eq!(fs::read(&mine).expect("読める"), b"mine");
        assert_eq!(
            fs::read(dir.path().join("target.tmp")).expect("読める"),
            b"mine2"
        );
    }

    #[test]
    fn 一時ファイルの名前が既にあれば作らずに失敗して中身も残る() {
        let dir = TestDir::new("fs_io_create_temp");
        let temp = dir.path().join("exists");
        fs::write(&temp, b"mine").expect("書ける");

        let result = create_temp(&temp);

        assert!(result.is_err());
        assert_eq!(fs::read(&temp).expect("読める"), b"mine");
    }

    #[test]
    // 5 バイトのファイルに上限 4 を指定する。
    fn 上限より大きいファイルは読まずに入力の誤りにする() {
        let dir = TestDir::new("fs_io_limited_big");
        let path = dir.path().join("big");
        fs::write(&path, b"12345").expect("書ける");

        let result = read_file_limited(&path, 4);

        assert!(matches!(result, Err(Error::InvalidInput(_))));
    }

    #[test]
    fn 上限ちょうどのファイルは読める() {
        let dir = TestDir::new("fs_io_limited_ok");
        let path = dir.path().join("ok");
        fs::write(&path, b"1234").expect("書ける");

        let result = read_file_limited(&path, 4);

        assert_eq!(result, Ok(b"1234".to_vec()));
    }

    #[test]
    fn 上限つきでも無いファイルは対象なしになる() {
        let dir = TestDir::new("fs_io_limited_missing");

        let result = read_file_limited(&dir.path().join("none"), 4);

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    // create_dir_all は、途中のフォルダもまとめて作る。
    fn フォルダの中の出力先は中にあると判定する() {
        let dir = TestDir::new("fs_io_inside_yes");
        fs::create_dir_all(dir.path().join(".paint/blobs")).expect("作れる");

        assert!(is_inside(
            &dir.path().join(".paint/out.png"),
            &dir.path().join(".paint")
        ));
        assert!(is_inside(
            &dir.path().join(".paint/blobs/x"),
            &dir.path().join(".paint")
        ));
    }

    #[test]
    // .paint/blobs/../out.png の本当の場所は .paint/out.png。見かけは blobs の下でも、中にある。
    fn 一つ上を指す名前を通っても中にあると判定する() {
        let dir = TestDir::new("fs_io_inside_dotdot");
        fs::create_dir_all(dir.path().join(".paint/blobs")).expect("作れる");
        let sneaky = dir.path().join(".paint/blobs/../out.png");

        assert!(is_inside(&sneaky, &dir.path().join(".paint")));
    }

    #[test]
    // .paint.tmp は名前が似ているだけで、.paint の中ではない。
    fn フォルダの外の出力先や無いフォルダは中にないと判定する() {
        let dir = TestDir::new("fs_io_inside_no");
        fs::create_dir_all(dir.path().join(".paint")).expect("作れる");

        assert!(!is_inside(
            &dir.path().join("out.png"),
            &dir.path().join(".paint")
        ));
        assert!(!is_inside(
            &dir.path().join(".paint.tmp/out.png"),
            &dir.path().join(".paint")
        ));
        assert!(!is_inside(
            &dir.path().join("a.png"),
            &dir.path().join("no_such_dir")
        ));
    }

    #[test]
    fn フォルダは通常のファイルでないので読まずに入力の誤りにする() {
        let dir = TestDir::new("fs_io_limited_dir");

        let result = read_file_limited(dir.path(), 4);

        assert!(matches!(&result, Err(Error::InvalidInput(m)) if m.contains("通常のファイル")));
    }

    #[cfg(unix)]
    #[test]
    // /dev/zero は、読むと 0 が終わりなく出てくる。
    fn デバイスのような終わりの無いものは読まずに入力の誤りにする() {
        let result = read_file_limited(Path::new("/dev/zero"), 4);

        assert!(matches!(&result, Err(Error::InvalidInput(m)) if m.contains("通常のファイル")));
    }

    #[test]
    fn 読み込みは上限の次の1バイトで止まる() {
        // io::repeat(7) は、7 を終わりなく返す読み手。上限をかけなければ、読み終わらない。
        let endless = io::repeat(7);

        let bytes = read_up_to(endless, 4).expect("読める");

        assert_eq!(bytes, vec![7; 5]);
    }
}
