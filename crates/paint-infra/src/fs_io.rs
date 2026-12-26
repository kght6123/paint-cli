use paint_usecase::error::Error;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[must_use]
pub fn io_error(context: &str, error: &io::Error) -> Error {
    let message = format!("{context}: {error}");
    if error.kind() == io::ErrorKind::NotFound {
        return Error::NotFound(message);
    }
    Error::Internal(message)
}

pub fn read_file(path: &Path) -> Result<Vec<u8>, Error> {
    fs::read(path).map_err(|error| io_error(&format!("{} を読めません", path.display()), &error))
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let temp = temp_path(path);
    let context = format!("{} に書けません", path.display());

    let write = || -> io::Result<()> {
        let mut file = File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    };
    write().map_err(|error| io_error(&context, &error))
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::{io_error, read_file, write_atomic};
    use crate::test_dir::TestDir;
    use paint_usecase::error::Error;
    use std::fs;
    use std::io;

    #[test]
    fn 無いファイルを読むと対象なしになる() {
        let dir = TestDir::new("fs_io_read_missing");

        let result = read_file(&dir.path().join("none.png"));

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn 権限などそれ以外の失敗は内部エラーになる() {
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
