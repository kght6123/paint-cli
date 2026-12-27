use crate::error::Error;
use crate::store::{FORMAT_VERSION, ImageRef, LogLine, Project, Store};
use paint_domain::hash::blake3_hex;
use paint_domain::image::Image;

/// プロジェクトを作る。保存の順番は、blob → ログ（通し番号つき）→ project.json → 確定（commit）。
/// 途中で止まっても、project.json が古いままなので、どこまで反映済みかがずれない。
/// # Errors
/// 保存に失敗したとき。そこから先は書かない。
// impl Store は「Store の約束を守る何か」。本物（ファイル）でも、テストの偽物でも渡せる。
// &mut は書き換える借り方。&Image は、画像を借りるだけ（コピーしない）。
pub fn init(store: &mut impl Store, app_version: &str, image: &Image) -> Result<Project, Error> {
    // 中身を書いてから、確定する。
    let project = start(store, app_version, image)?;

    store.commit()?;

    Ok(project)
}

// start は確定の前まで。リプレイは、init のあとも操作を続けるので、確定を最後に回す。
pub(crate) fn start(
    store: &mut impl Store,
    app_version: &str,
    image: &Image,
) -> Result<Project, Error> {
    // 画素から名前（ハッシュ）を決める。同じ画素なら同じ名前になる。
    let blob = blake3_hex(image.pixels());
    // ImageRef { 名前: 値, ... } で構造体を作る。
    let image_ref = ImageRef {
        // .clone() は値を複製する。blob は後でも使うので、ここでは複製を渡す。
        blob: blob.clone(),
        height: image.height(),
        width: image.width(),
    };
    let header = LogLine::Header {
        // .to_string() は、&str（借りた文字）から持ち主のある String を作る。
        app_version: app_version.to_string(),
        format: FORMAT_VERSION,
        input_blake3: blob.clone(),
    };
    // seq: 1 は、ログの最初の操作の通し番号。
    let operation = LogLine::Init {
        image: image_ref.clone(),
        seq: 1,
    };
    // project.json の中身。last_seq はいま書いたログの最後の番号と同じ、revision は作った直後なので 1。
    let project = Project {
        checkpoints: Vec::new(),
        image: image_ref,
        last_seq: 1,
        next_region: 1,
        project_revision: 1,
        regions: Vec::new(),
    };

    // ここから先が、ファイルを変える実行。順番は 1) blob 2) ログのヘッダ 3) 操作の行 4) project.json。
    // どれかが失敗したら、? でそこで抜け、あとの書き込みはしない。
    store.put_blob(&blob, image.pixels())?;
    store.append_log(&header)?;
    store.append_log(&operation)?;
    store.write_project(&project)?;

    // 最後の式（; なし）が戻り値。作った Project を返す。
    Ok(project)
}

#[cfg(test)]
mod tests {
    // テストでは、ファイルの代わりにメモリ上の偽物を使う。
    use super::init;
    use crate::error::Error;
    use crate::store::{ImageRef, LogLine, Project, Store};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;

    // メモリ上の偽の保存。呼ばれた順番と、書かれた中身を覚える。Default は FakeStore::default() で空の状態を作れる。
    // &'static str は、プログラムの最後まで生きる文字（"blob" のような書き込み済みの文字）。Option は、値がある（Some）か無い（None）か。
    // fail_on に名前を入れると、その段で失敗を返す（途中で止まったときの確認に使う）。
    #[derive(Default)]
    struct FakeStore {
        calls: Vec<&'static str>,
        fail_on: Option<&'static str>,
        lines: Vec<LogLine>,
        blobs: Vec<(String, Vec<u8>)>,
        project: Option<Project>,
    }

    // 偽物の中で使う補助。
    impl FakeStore {
        // 呼ばれた段を記録して、fail_on と同じ名前なら失敗を返す。
        fn step(&mut self, name: &'static str) -> Result<(), Error> {
            // push は Vec の最後に足す。
            self.calls.push(name);
            if self.fail_on == Some(name) {
                // format! は文字列を組み立てるマクロ。{name} は変数 name を埋める。
                return Err(Error::Internal(format!("{name} に失敗")));
            }
            Ok(())
        }
    }

    // 偽物に Store の約束を実装する。本物と同じ形で init に渡せる。
    impl Store for FakeStore {
        // init は新しい保存を作るので呼ばない（切り詰めるログが無い）。呼ばれたら記録に残る。
        fn discard_unconfirmed(&mut self, _last_seq: u64) -> Result<(), Error> {
            self.step("truncate")
        }

        fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
            self.step("log")?;
            self.lines.push(line.clone());
            Ok(())
        }

        // commit も1段として記録する。
        fn commit(&mut self) -> Result<(), Error> {
            self.step("commit")
        }

        fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error> {
            self.step("blob")?;
            self.blobs.push((hash.to_string(), pixels.to_vec()));
            Ok(())
        }

        fn write_project(&mut self, project: &Project) -> Result<(), Error> {
            self.step("project")?;
            self.project = Some(project.clone());
            Ok(())
        }
    }

    // 2×1 画素の画像を作る補助。
    fn image_with(pixels: Vec<u8>) -> Image {
        Image::new(2, 1, pixels).expect("長さは合っている")
    }

    #[test]
    fn 保存の順番は_blob_ログ_プロジェクトの順になる() {
        let image = image_with(vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let mut store = FakeStore::default();

        init(&mut store, "0.1.0", &image).expect("保存できる");

        // ログはヘッダと操作の2回呼ばれる。
        assert_eq!(store.calls, ["blob", "log", "log", "project", "commit"]);
    }

    #[test]
    fn blob_の名前は画素のハッシュで中身は画素そのもの() {
        let pixels = vec![9, 8, 7, 6, 5, 4, 3, 2];
        let image = image_with(pixels.clone());
        let mut store = FakeStore::default();

        init(&mut store, "0.1.0", &image).expect("保存できる");

        assert_eq!(store.blobs, [(blake3_hex(&pixels), pixels)]);
    }

    #[test]
    fn ログの先頭は形式とアプリの版と入力のハッシュを持ち次の行は通し番号1() {
        let pixels = vec![0, 0, 0, 255, 255, 255, 255, 128];
        let hash = blake3_hex(&pixels);
        let mut store = FakeStore::default();

        init(&mut store, "9.9.9", &image_with(pixels)).expect("保存できる");

        let image = ImageRef {
            blob: hash.clone(),
            height: 1,
            width: 2,
        };
        assert_eq!(
            store.lines,
            [
                LogLine::Header {
                    app_version: "9.9.9".to_string(),
                    format: 1,
                    input_blake3: hash,
                },
                LogLine::Init { image, seq: 1 },
            ]
        );
    }

    #[test]
    fn プロジェクトの最後の通し番号はログの最後の行と同じ() {
        let mut store = FakeStore::default();

        let project = init(&mut store, "0.1.0", &image_with(vec![0; 8])).expect("保存できる");

        assert_eq!(store.project, Some(project.clone()));
        assert_eq!((project.last_seq, project.project_revision), (1, 1));
        assert_eq!(project.image.blob, blake3_hex(&[0; 8]));
    }

    #[test]
    fn blob_の保存に失敗したらログもプロジェクトも書かない() {
        // ..FakeStore::default() は、残りのフィールドを既定の値で埋める（構造体の更新の書き方）。
        let mut store = FakeStore {
            fail_on: Some("blob"),
            ..FakeStore::default()
        };

        let result = init(&mut store, "0.1.0", &image_with(vec![0; 8]));

        assert!(result.is_err());
        assert_eq!(store.calls, ["blob"]);
    }

    #[test]
    fn ログの追記に失敗したらプロジェクトは書かない() {
        let mut store = FakeStore {
            fail_on: Some("log"),
            ..FakeStore::default()
        };

        let result = init(&mut store, "0.1.0", &image_with(vec![0; 8]));

        assert!(result.is_err());
        assert!(store.project.is_none());
    }

    #[test]
    // project のところで失敗させる。commit まで進まないことを、記録された段で見る。
    fn プロジェクトの書き込みに失敗したら確定しない() {
        let mut store = FakeStore {
            fail_on: Some("project"),
            ..FakeStore::default()
        };

        let result = init(&mut store, "0.1.0", &image_with(vec![0; 8]));

        assert!(result.is_err());
        assert_eq!(store.calls, ["blob", "log", "log", "project"]);
    }

    #[test]
    fn 確定に失敗したらエラーを返す() {
        let mut store = FakeStore {
            fail_on: Some("commit"),
            ..FakeStore::default()
        };

        let result = init(&mut store, "0.1.0", &image_with(vec![0; 8]));

        assert!(matches!(result, Err(Error::Internal(_))));
    }
}
