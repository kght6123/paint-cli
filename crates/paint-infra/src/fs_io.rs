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
        // rename は名前を付け替える。最後の式なので、その結果がクロージャの値になる。
        fs::rename(&temp, path)
    };
    // write() でクロージャを動かし、失敗なら paint の Error にして返す。
    write().map_err(|error| io_error(&context, &error))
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
    use super::{io_error, read_file, write_atomic};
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
}
