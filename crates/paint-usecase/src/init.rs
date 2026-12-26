use crate::error::Error;
use crate::store::{FORMAT_VERSION, ImageRef, LogLine, Project, Store};
use paint_domain::hash::blake3_hex;
use paint_domain::image::Image;

pub fn init(store: &mut impl Store, app_version: &str, image: &Image) -> Result<Project, Error> {
    let blob = blake3_hex(image.pixels());
    let image_ref = ImageRef {
        blob: blob.clone(),
        height: image.height(),
        width: image.width(),
    };
    let header = LogLine::Header {
        app_version: app_version.to_string(),
        format: FORMAT_VERSION,
        input_blake3: blob.clone(),
    };
    let operation = LogLine::Init {
        image: image_ref.clone(),
        seq: 1,
    };
    let project = Project {
        image: image_ref,
        last_seq: 1,
        project_revision: 1,
    };

    store.put_blob(&blob, image.pixels())?;
    store.append_log(&header)?;
    store.append_log(&operation)?;
    store.write_project(&project)?;

    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::init;
    use crate::error::Error;
    use crate::store::{ImageRef, LogLine, Project, Store};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;

    #[derive(Default)]
    struct FakeStore {
        calls: Vec<&'static str>,
        fail_on: Option<&'static str>,
        lines: Vec<LogLine>,
        blobs: Vec<(String, Vec<u8>)>,
        project: Option<Project>,
    }

    impl FakeStore {
        fn step(&mut self, name: &'static str) -> Result<(), Error> {
            self.calls.push(name);
            if self.fail_on == Some(name) {
                return Err(Error::Internal(format!("{name} に失敗")));
            }
            Ok(())
        }
    }

    impl Store for FakeStore {
        fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
            self.step("log")?;
            self.lines.push(line.clone());
            Ok(())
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

    fn image_with(pixels: Vec<u8>) -> Image {
        Image::new(2, 1, pixels).expect("長さは合っている")
    }

    #[test]
    fn 保存の順番は_blob_ログ_プロジェクトの順になる() {
        let image = image_with(vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let mut store = FakeStore::default();

        init(&mut store, "0.1.0", &image).expect("保存できる");

        assert_eq!(store.calls, ["blob", "log", "log", "project"]);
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
}
