use std::fs;
use std::path::{Path, PathBuf};
use std::process;

// テスト用の一時フォルダ。作ったフォルダの場所を持ち、Drop で消す。同じ名前を2つのテストで使うと消し合うので、名前はテストごとに変える。
pub struct TestDir {
    path: PathBuf,
}

impl TestDir {
    // std::env::temp_dir() は OS の一時フォルダ。名前に、ラベルとプロセス番号を入れる。
    pub fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("paint-infra-{label}-{}", process::id()));
        // let _ = ... は、結果（失敗してもよい）を使わない印。前のテストの残りがあれば消す。
        let _ = fs::remove_dir_all(&path);
        // unwrap_or_else(|e| ...) は、失敗のときだけクロージャを動かして値を作る。panic! は、メッセージを出してテストを落とす。
        // expect はテストの #[test] の中でしか使えないので、補助関数ではこの形にする。
        fs::create_dir_all(&path).unwrap_or_else(|error| panic!("作れません: {error}"));
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

// Drop は、変数が使われなくなるとき（スコープの終わり）に自動で動く後始末。テストが失敗して途中で止まっても片付く。
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
