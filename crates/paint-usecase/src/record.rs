use crate::error::Error;
use crate::store::{ImageRef, LogLine, Project, ProjectReader, Store};

// 新しく書く blob。名前（ハッシュ）と画素。
// 'a は、借りた値が生きている長さの名前（ライフタイム）。hash と pixels は、呼ぶ側の持ち物を借りるだけで、コピーしない。
pub struct NewBlob<'a> {
    pub hash: &'a str,
    pub pixels: &'a [u8],
}

/// 操作を1つ記録する。保存の順番は、切り詰め（未確定のログを捨てる）→ blob → ログ（次の通し番号つき）→ project.json。
/// 通し番号は、いまの last_seq に 1 を足したもの。project_revision も 1 上がる。書く前に、渡された project が保存先の project.json と同じかを確かめる（読み込んだあとに他の paint が変えていないか。理由: 古い project から次の通し番号を決めると、番号が重なったり、他の変更を上書きしたりするため）。
/// # Errors
/// 渡された project が保存先の project.json と違うとき（`Error::Conflict`）、通し番号か project_revision があふれるとき（`Error::Internal`）。どちらも何も書かない。保存に失敗したときは、そこから先は書かない。
// impl Store は「Store の約束を守る何か」。&mut は書き換える借り方。&[NewBlob<'_>] は、NewBlob の並び（スライス）を借りる。'_ は「借りる長さは推論に任せる」の意味。
// impl FnOnce(u64) -> LogLine は「1回だけ呼べる、u64 を受け取って LogLine を返す関数」。通し番号を決めてから、ログの行を作らせるために渡す。
pub fn record(
    store: &mut (impl Store + ProjectReader),
    project: &Project,
    blobs: &[NewBlob<'_>],
    image: ImageRef,
    make_line: impl FnOnce(u64) -> LogLine,
) -> Result<Project, Error> {
    // record は、画像だけを差し替える編集（|next| next.image = image）で、record_with に任せる。ほかの項目は、いまのまま引き継ぐ。
    record_with(store, project, blobs, |next| next.image = image, make_line)
}

/// `record` と同じ順番で書くが、操作のあとの project を、`edit` で好きに書き換えて作る。region add（範囲の一覧）や checkpoint・rollback（チェックポイントの一覧と範囲と画像）のように、画像のほかも変える操作のため。
/// `edit` が受け取る project は、通し番号（last_seq）と project_revision を、操作のあとの値にしてある。`edit` は、この 2 つを書き換えてはいけない。
/// # Errors
/// `record` と同じ。
pub fn record_with(
    store: &mut (impl Store + ProjectReader),
    project: &Project,
    blobs: &[NewBlob<'_>],
    // impl FnOnce(&mut Project) は、「project を書き換える借り方で受け取って、1 回だけ呼べる関数」。
    edit: impl FnOnce(&mut Project),
    make_line: impl FnOnce(u64) -> LogLine,
) -> Result<Project, Error> {
    // 通し番号を先に決める。あふれるなら、ここで抜けて、何も書かない。
    let seq = next_seq(project)?;
    // project_revision も同じ。止まるまで上げ続けると、同じ番号が 2 回出て、読み込み直しの確かめが効かなくなるので、最大値で止めずにエラーにする。
    let revision = next_revision(project)?;
    // 通し番号と版を進めた project。..project.clone() は、残りの項目を複製して引き継ぐ書き方。
    let advanced = Project {
        last_seq: seq,
        project_revision: revision,
        ..project.clone()
    };
    // 編集のあとの project。ブロック { } の最後の式が、その値になる。mut は、edit が書き換える印。
    let next = {
        let mut next = advanced;
        edit(&mut next);
        next
    };

    // 書く前に確かめる。違えば Conflict（終了コード4）で、何も書かずに抜ける。
    ensure_current(store, project)?;
    // 切り詰めてから書く。前の paint が途中で止まって残した、last_seq より後ろのログ行や半端な行を、先に捨てる（残したまま足すと、通し番号が重なったり、JSON が壊れたりする）。
    store.discard_unconfirmed(project.last_seq)?;
    // for は、並びの要素を順に取り出して繰り返す。1) blob を全部書く。どれかが失敗したら、? でそこで抜ける。
    for blob in blobs {
        store.put_blob(blob.hash, blob.pixels)?;
    }
    // 2) ログに1行足す。make_line(seq) で、通し番号つきの行を作る。
    store.append_log(&make_line(seq))?;
    // 3) 最後に project.json。これが書けて初めて、「この操作は確定」になる。ここまでで止まっても、last_seq が古いままなので、次の record が最初に後ろのログ行を捨てる（discard_unconfirmed）。
    store.write_project(&next)?;

    Ok(next)
}

/// --expected-revision が指定されていて、いまの project_revision と違えば、競合（終了コード4）。何も書く前に呼ぶ。
/// # Errors
/// 指定された版が、project の project_revision と違うとき（`Error::Conflict`）。
pub fn ensure_expected_revision(project: &Project, expected: Option<u64>) -> Result<(), Error> {
    // Option の中身を取り出す。指定が無い（None）なら、確かめない。
    if let Some(expected) = expected
        // if let の条件に && で続ける（let チェーン）。指定があって、かつ版が違うときだけ中に入る。
        && expected != project.project_revision
    {
        // 早期 return。何も書く前に、競合として終わる。
        return Err(Error::Conflict(format!(
            "project_revision が違います（指定 {expected}、現在 {}）。読み直してください",
            project.project_revision
        )));
    }
    // () は「値なし」。確かめ終わっただけで、返す値は無い。
    Ok(())
}

// 渡された project が、保存先の project.json と同じかを確かめる。違えば Conflict（終了コード4）。
pub(crate) fn ensure_current(store: &impl ProjectReader, project: &Project) -> Result<(), Error> {
    if &store.read_project()? != project {
        return Err(Error::Conflict(
            "project.json が読み込んだ後に変わっています。読み直してください".to_string(),
        ));
    }
    Ok(())
}

// いまの last_seq に 1 を足す。checked_add は、あふれたら None を返す足し算。ok_or_else は、None のときだけエラーを作る。
fn next_seq(project: &Project) -> Result<u64, Error> {
    project
        .last_seq
        .checked_add(1)
        .ok_or_else(|| Error::Internal("通し番号があふれました".to_string()))
}

// いまの project_revision に 1 を足す。next_seq と同じく、あふれたら内部エラー。
fn next_revision(project: &Project) -> Result<u64, Error> {
    project
        .project_revision
        .checked_add(1)
        .ok_or_else(|| Error::Internal("project_revision があふれました".to_string()))
}

#[cfg(test)]
mod tests {
    use super::{NewBlob, ensure_expected_revision, record, record_with};
    use crate::error::Error;
    use crate::store::{Checkpoint, ImageRef, LogLine, Project, ProjectReader, Region, Store};

    #[derive(Default)]
    struct FakeStore {
        calls: Vec<&'static str>,
        fail_on: Option<&'static str>,
        lines: Vec<LogLine>,
        project: Option<Project>,
    }

    impl FakeStore {
        // 呼ばれた段を記録して、fail_on と同じ名前なら失敗を返す（init.rs のテストの偽物と同じ形）。
        fn step(&mut self, name: &'static str) -> Result<(), Error> {
            self.calls.push(name);
            if self.fail_on == Some(name) {
                return Err(Error::Internal(format!("{name} に失敗")));
            }
            Ok(())
        }
    }

    impl ProjectReader for FakeStore {
        fn read_blob(&self, _hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
            Err(Error::NotFound("blob".to_string()))
        }

        fn read_project(&self) -> Result<Project, Error> {
            self.project
                .clone()
                .ok_or_else(|| Error::NotFound("project.json".to_string()))
        }
    }

    impl Store for FakeStore {
        fn discard_unconfirmed(&mut self, _last_seq: u64) -> Result<(), Error> {
            self.step("truncate")
        }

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
            checkpoints: Vec::new(),
            image: image("old"),
            last_seq: 4,
            next_region: 1,
            project_revision: 7,
            regions: Vec::new(),
        }
    }

    // 通し番号を受け取って Init の行を作る関数を返す。move は、image をクロージャの中へ移す指定。
    fn line(image: ImageRef) -> impl FnOnce(u64) -> LogLine {
        move |seq| LogLine::Init { image, seq }
    }

    // 保存先に current() が入っている偽の保存。
    fn stored() -> FakeStore {
        FakeStore {
            project: Some(current()),
            ..FakeStore::default()
        }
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
    fn 保存の順番は_切り詰め_blob_ログ_プロジェクトの順になる() {
        let mut store = stored();

        record(
            &mut store,
            &current(),
            &blobs(),
            image("new"),
            line(image("new")),
        )
        .expect("記録できる");

        assert_eq!(store.calls, ["truncate", "blob", "blob", "log", "project"]);
    }

    #[test]
    fn 通し番号は前の_last_seq_に1足した値になる() {
        let mut store = stored();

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
        let mut store = stored();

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
            ..stored()
        };

        let result = record(
            &mut store,
            &current(),
            &blobs(),
            image("new"),
            line(image("new")),
        );

        assert!(result.is_err());
        assert_eq!(store.calls, ["truncate", "blob"]);
    }

    #[test]
    fn ログの追記に失敗したらプロジェクトは書かない() {
        let mut store = FakeStore {
            fail_on: Some("log"),
            ..stored()
        };

        let result = record(
            &mut store,
            &current(),
            &[],
            image("new"),
            line(image("new")),
        );

        assert!(result.is_err());
        assert_eq!(store.calls, ["truncate", "log"]);
        assert_eq!(store.project, Some(current()));
    }

    #[test]
    // ..current() は、残りのフィールドを current() の値で埋める。
    fn 通し番号があふれるときは何も書かず内部エラーになる() {
        let full = Project {
            last_seq: u64::MAX,
            ..current()
        };
        let mut store = FakeStore {
            project: Some(full.clone()),
            ..FakeStore::default()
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

    #[test]
    // next_seq のテストと同じ形。project_revision が最大値のときも、何も書かずに内部エラー。
    fn project_revision_があふれるときは何も書かず内部エラーになる() {
        let full = Project {
            project_revision: u64::MAX,
            ..current()
        };
        let mut store = FakeStore {
            project: Some(full.clone()),
            ..FakeStore::default()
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

    #[test]
    // project_revision が1つ古い project を渡す（読み込んだあとで、他の paint が更新したのと同じ状態）。
    fn 渡された_project_が保存先と違えば競合で何も書かない() {
        let mut store = stored();
        let stale = Project {
            project_revision: 6,
            ..current()
        };

        let result = record(
            &mut store,
            &stale,
            &blobs(),
            image("new"),
            line(image("new")),
        );

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    // 保存先に project が無い偽の保存（FakeStore::default()）。読めない（対象なし）ので、そのエラーを返す。
    fn 保存先の_project_json_を読めなければそのエラーを返し何も書かない() {
        let mut store = FakeStore::default();

        let result = record(
            &mut store,
            &current(),
            &blobs(),
            image("new"),
            line(image("new")),
        );

        assert!(matches!(result, Err(Error::NotFound(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    // fail_on に "truncate" を入れると、discard_unconfirmed が失敗する偽の保存。
    fn 切り詰めに失敗したら何も書かない() {
        let mut store = FakeStore {
            fail_on: Some("truncate"),
            ..stored()
        };

        let result = record(
            &mut store,
            &current(),
            &blobs(),
            image("new"),
            line(image("new")),
        );

        assert!(result.is_err());
        assert_eq!(store.calls, ["truncate"]);
    }

    fn region(id: &str) -> Region {
        Region {
            feather: 0.5,
            id: id.to_string(),
            polygon: vec![(0.0, 0.0), (4.0, 0.0), (0.0, 4.0)],
        }
    }

    #[test]
    fn record_はいまの範囲の一覧をそのまま引き継ぐ() {
        let with_regions = Project {
            regions: vec![region("r1")],
            ..current()
        };
        let mut store = FakeStore {
            project: Some(with_regions.clone()),
            ..FakeStore::default()
        };

        let project = record(
            &mut store,
            &with_regions,
            &[],
            image("new"),
            line(image("new")),
        )
        .expect("記録できる");

        assert_eq!(project.regions, [region("r1")]);
    }

    #[test]
    // edit は、通し番号と版を進めたあとの project を受け取って書き換える。新しい project は、その結果。
    fn record_with_は編集した範囲の一覧とチェックポイントを新しい_project_にする() {
        let mut store = stored();

        let project = record_with(
            &mut store,
            &current(),
            &[],
            |next| {
                next.regions = vec![region("r1"), region("r2")];
                next.next_region = 3;
                next.checkpoints.push(checkpoint(next));
            },
            line(image("old")),
        )
        .expect("記録できる");

        assert_eq!(project.regions, [region("r1"), region("r2")]);
        assert_eq!(project.next_region, 3);
        assert_eq!(store.project, Some(project));
        assert_eq!(store.calls, ["truncate", "log", "project"]);
    }

    #[test]
    // edit が見る project は、操作のあとの通し番号と版を持つ（チェックポイントが、自分の seq と版を書けるように）。
    fn record_with_の編集は操作のあとの通し番号と版を受け取る() {
        let mut store = stored();

        let project = record_with(
            &mut store,
            &current(),
            &[],
            |next| next.checkpoints.push(checkpoint(next)),
            line(image("old")),
        )
        .expect("記録できる");

        assert_eq!(project.checkpoints[0].seq, 5);
        assert_eq!(project.checkpoints[0].project_revision, 8);
        assert_eq!((project.last_seq, project.project_revision), (5, 8));
    }

    fn checkpoint(next: &Project) -> Checkpoint {
        Checkpoint {
            id: "cp-0001".to_string(),
            image: next.image.clone(),
            name: None,
            project_revision: next.project_revision,
            regions: next.regions.clone(),
            restored_from: None,
            seq: next.last_seq,
        }
    }

    #[test]
    fn 指定した版が違えば競合で合うか指定が無ければ通る() {
        let project = current();

        assert!(ensure_expected_revision(&project, None).is_ok());
        assert!(ensure_expected_revision(&project, Some(7)).is_ok());
        assert!(matches!(
            ensure_expected_revision(&project, Some(6)),
            Err(Error::Conflict(_))
        ));
        assert!(matches!(
            ensure_expected_revision(&project, Some(8)),
            Err(Error::Conflict(_))
        ));
    }
}
