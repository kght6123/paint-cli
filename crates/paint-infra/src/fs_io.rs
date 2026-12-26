use paint_usecase::error::Error;
// self は、fs 自身（fs::read のように使う）を { } の中で一緒に読み込む。File はファイルを表す型。
// std::io は入出力の部品。Write は write_all を使うための trait。
use std::fs::{self, File};
use std::io::{self, Write};
// Path は借りたパス、PathBuf は持ち主のあるパス（&str と String の関係と同じ）。
use std::path::{Path, PathBuf};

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

/// 大きさを先に調べて、上限を超えていれば読まずに断る。巨大なファイルでメモリを使い切らないため。
/// # Errors
/// 上限より大きいとき（`Error::InvalidInput`）、ファイルが無いとき（`Error::NotFound`）、読めないとき。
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

pub fn read_file_limited(path: &Path, max_len: u64) -> Result<Vec<u8>, Error> {
    let context = format!("{} を調べられません", path.display());
    // fs::metadata は、ファイルの情報（大きさなど）。中身は読まない。.len() が大きさ（バイト）。
    let len = fs::metadata(path)
        .map_err(|error| io_error(&context, &error))?
        .len();
    if len > max_len {
        return Err(Error::InvalidInput(format!(
            "{} が大きすぎます（{len} バイト、上限 {max_len} バイト）",
            path.display()
        )));
    }
    read_file(path)
}

/// ファイルを「全部書けたときだけ」置き換える。一時ファイル（名前の最後に .tmp）に書いて、rename で名前を付け替える。
/// 書いている途中で止まっても、元のファイルは壊れない（rename は一瞬で終わる）。
/// # Errors
/// 書けなかったとき。
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let temp = temp_path(path);
    let context = format!("{} に書けません", path.display());

    // || { ... } は引数なしのクロージャ。ここでは、? をまとめて使うために、書く処理を1つのクロージャにして変数 write に入れる。
    // io::Result<()> は Result<(), io::Error> の短い書き方。
    let write = || -> io::Result<()> {
        // File::create はファイルを作る（あれば空にする）。mut は、後で書き換える変数の印。
        let mut file = File::create(&temp)?;
        // write_all は全部書く。
        file.write_all(bytes)?;
        // sync_all は、OS が持っている分をディスクに書き出させる（停電でも消えにくくする）。
        file.sync_all()?;
        // rename は名前を付け替える。
        fs::rename(&temp, path)?;
        sync_parent(path)
    };
    let result = write();
    // 失敗したときは、一時ファイルを残さない（rename の失敗などで、ゴミが溜まらないように）。成功したときは、もう無いので何もしない。
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|error| io_error(&context, &error))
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

// 一時ファイルの名前を作る。project.json なら project.json.tmp。OsString は OS のパスの文字（UTF-8 でないものも含む）。
fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    // テストは、使う関数を上のファイルから読み込む。
    use super::{io_error, is_inside, read_file, read_file_limited, write_atomic};
    // crate:: は、このクレートの一番上から数えたパス。
    use crate::test_dir::TestDir;
    use paint_usecase::error::Error;
    use std::fs;
    use std::io;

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
        assert!(!dir.path().join("project.json.tmp").exists());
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
        assert!(!dir.path().join("target.tmp").exists());
        assert!(target.join("keep").is_file());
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
}
