use crate::error::Error;
use crate::store::{ImageRef, LogLine, Project, Store};

pub struct NewBlob<'a> {
    pub hash: &'a str,
    pub pixels: &'a [u8],
}

pub fn record(
    store: &mut impl Store,
    project: &Project,
    blobs: &[NewBlob<'_>],
    image: ImageRef,
    make_line: impl FnOnce(u64) -> LogLine,
) -> Result<Project, Error> {
    let seq = next_seq(project)?;
    let next = Project {
        image,
        last_seq: seq,
        project_revision: project.project_revision.saturating_add(1),
    };

    for blob in blobs {
        store.put_blob(blob.hash, blob.pixels)?;
    }
    store.append_log(&make_line(seq))?;
    store.write_project(&next)?;

    Ok(next)
}

fn next_seq(project: &Project) -> Result<u64, Error> {
    project
        .last_seq
        .checked_add(1)
        .ok_or_else(|| Error::Internal("通し番号があふれました".to_string()))
}

#[cfg(test)]
mod tests {
    use super::{NewBlob, record};
    use crate::error::Error;
    use crate::store::{ImageRef, LogLine, Project, Store};

    #[derive(Default)]
    struct FakeStore {
        calls: Vec<&'static str>,
        fail_on: Option<&'static str>,
        lines: Vec<LogLine>,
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

        fn commit(&mut self) -> Result<(), Error> {
            self.step("commit")
        }

        fn put_blob(&mut self, _hash: &str, _pixels: &[u8]) -> Result<(), Error> {
            self.step("blob")
        }

        fn write_project(&mut self, project: &Project) -> Result<(), Error> {
            self.step("project")?;
            self.project = Some(project.clone());
            Ok(())
        }
    }

    fn image(blob: &str) -> ImageRef {
        ImageRef {
            blob: blob.to_string(),
            height: 1,
            width: 1,
        }
    }

    fn current() -> Project {
        Project {
            image: image("old"),
            last_seq: 4,
            project_revision: 7,
        }
    }

    fn line(image: ImageRef) -> impl FnOnce(u64) -> LogLine {
        move |seq| LogLine::Init { image, seq }
    }

    fn blobs() -> [NewBlob<'static>; 2] {
        [
            NewBlob {
                hash: "a",
                pixels: &[1],
            },
            NewBlob {
                hash: "b",
                pixels: &[2],
            },
        ]
    }

    #[test]
    fn 保存の順番は_blob_ログ_プロジェクトの順になる() {
        let mut store = FakeStore::default();

        record(
            &mut store,
            &current(),
            &blobs(),
            image("new"),
            line(image("new")),
        )
        .expect("記録できる");

        assert_eq!(store.calls, ["blob", "blob", "log", "project"]);
    }

    #[test]
    fn 通し番号は前の_last_seq_に1足した値になる() {
        let mut store = FakeStore::default();

        record(
            &mut store,
            &current(),
            &[],
            image("new"),
            line(image("new")),
        )
        .expect("記録できる");

        assert_eq!(
            store.lines,
            [LogLine::Init {
                image: image("new"),
                seq: 5
            }]
        );
    }

    #[test]
    fn プロジェクトは新しい通し番号と版と画像になる() {
        let mut store = FakeStore::default();

        let project = record(
            &mut store,
            &current(),
            &[],
            image("new"),
            line(image("new")),
        )
        .expect("記録できる");

        assert_eq!(project.last_seq, 5);
        assert_eq!(project.project_revision, 8);
        assert_eq!(project.image, image("new"));
        assert_eq!(store.project, Some(project));
    }

    #[test]
    fn blob_の書き込みに失敗したらログもプロジェクトも書かない() {
        let mut store = FakeStore {
            fail_on: Some("blob"),
            ..FakeStore::default()
        };

        let result = record(
            &mut store,
            &current(),
            &blobs(),
            image("new"),
            line(image("new")),
        );

        assert!(result.is_err());
        assert_eq!(store.calls, ["blob"]);
    }

    #[test]
    fn ログの追記に失敗したらプロジェクトは書かない() {
        let mut store = FakeStore {
            fail_on: Some("log"),
            ..FakeStore::default()
        };

        let result = record(
            &mut store,
            &current(),
            &[],
            image("new"),
            line(image("new")),
        );

        assert!(result.is_err());
        assert_eq!(store.calls, ["log"]);
        assert_eq!(store.project, None);
    }

    #[test]
    fn 通し番号があふれるときは何も書かず内部エラーになる() {
        let mut store = FakeStore::default();
        let full = Project {
            last_seq: u64::MAX,
            ..current()
        };

        let result = record(
            &mut store,
            &full,
            &blobs(),
            image("new"),
            line(image("new")),
        );

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(store.calls.is_empty());
    }
}
