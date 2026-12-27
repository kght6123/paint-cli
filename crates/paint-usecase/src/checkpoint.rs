// crate:: は、このクレート（paint-usecase）の一番上から数えたパス。use は他のモジュールの名前を使えるようにする。
use crate::error::Error;
// 保存の順番（blob → ログ → project.json）と、版の確かめは、record.rs の部品を使う。
use crate::record::{ensure_expected_revision, record_with};
// dry-run の結果（bbox とタイルの数）は、region add と同じ型を使う。
use crate::region::RegionPreview;
// Checkpoint は、チェックポイント 1 つ分の型。checkpoint_number は、id（cp-0001）から番号（1）を取り出す関数。
use crate::store::{Checkpoint, LogLine, Project, ProjectReader, Store, checkpoint_number};
// Bounds は、画像の中の長方形。tile_count は、その長方形が触れるタイル（256 四方）の数。
use paint_domain::region::{Bounds, tile_count};

// 名前の長さの上限（文字の数）。const は、変わらない値（定数）。usize は、数や長さに使う整数。
const MAX_NAME_CHARS: usize = 100;

// checkpoint の頼み方。name は付けたい名前（無くてもよい）、expected_revision は指定されたときだけ、いまの project_revision と合うか確かめる。
// Option<u64> は、付けなければ None。Option<String> は、持ち主のある文字（String）で、付けなくてもよい名前。
pub struct CheckpointRequest {
    pub expected_revision: Option<u64>,
    pub name: Option<String>,
}

// これから作る（dry-run）チェックポイントの id と、影響する範囲。範囲は、画像の全体（画像を丸ごと残す・戻すため）。
// derive の意味は error.rs で説明済み。RegionPreview は、region add の dry-run と同じ（bbox とタイルの数）。
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub id: String,
    pub preview: RegionPreview,
}

// 作った（rollback では、戻して作り直した）結果。blob はいまの画像の名前、id は新しいチェックポイントの id、project_revision は書いたあとの版。
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub blob: String,
    pub id: String,
    pub project_revision: u64,
}

/// いまの状態（画像と範囲の一覧）を、新しい id（cp-0001 の形）のチェックポイントとして残す。画像と範囲は変わらず、チェックポイントの一覧が 1 つ増える。保存の順番は `record_with` のとおり（blob は書かない）。project_revision と last_seq は上がる。
/// # Errors
/// プロジェクトが無いとき（3）、`expected_revision` が違うとき（4）、名前が不正なとき（2）、project.json が壊れているとき・番号があふれるとき（1）、保存に失敗したとき。
// 書く約束 Store と読む約束 ProjectReader の両方を満たす値を、書き換える借り方（&mut）で受け取る（fill と同じ形）。
pub fn checkpoint(
    store: &mut (impl Store + ProjectReader),
    request: &CheckpointRequest,
) -> Result<Saved, Error> {
    // いまの project.json を読む。無ければ、対象なし（終了コード3）で抜ける。? は、Err ならその場で関数を抜ける。
    let project = store.read_project()?;
    // 書く前に、版と名前を全部確かめる。ここで失敗すれば、何も書かない。
    let planned = plan(&project, request)?;
    // ログの行と、編集のクロージャが、それぞれ持ち去る複製（clone() は複製。クロージャは、使った値を持ち去るので、2 つに分けて渡す）。
    let id = planned.id.clone();
    let edit_id = planned.id.clone();
    let name = request.name.clone();
    let edit_name = request.name.clone();
    let image = project.image.clone();

    // blob → ログ → project.json の順で書く（record_with。画像は変わらないので blob は空）。
    let next = record_with(
        store,
        &project,
        // &[] は、空のスライス（書く blob は無い）。
        &[],
        // 編集は、操作のあとの project に、いまの状態のチェックポイントを足す。|next| { ... } は、project を受け取るクロージャ。push は、並びの末尾に足す。
        |next| {
            let made = snapshot(next, edit_id, edit_name, None);
            next.checkpoints.push(made);
        },
        // |seq| ... は、通し番号を受け取って、ログの行を作るクロージャ。名前の同じ変数（id など）は、名前だけで書ける。
        |seq| LogLine::Checkpoint {
            id,
            image,
            name,
            seq,
        },
    )?;

    // 書き終えた project から、画像の名前と版を取る。planned.id は、決めておいた id。
    Ok(Saved {
        blob: next.image.blob,
        id: planned.id,
        project_revision: next.project_revision,
    })
}

/// 作ったときの id と、影響する範囲（画像の全体）だけを返す。何も書かない。確かめは、本番と同じ。
/// # Errors
/// `checkpoint` と同じ（書き込みの失敗を除く）。
pub fn checkpoint_preview(
    source: &impl ProjectReader,
    request: &CheckpointRequest,
) -> Result<Planned, Error> {
    // 読むだけ。読む約束 ProjectReader だけを受け取るので、何も書けない。
    let project = source.read_project()?;

    // 最後の式（; なし）が、戻り値。
    plan(&project, request)
}

// 操作のあとの project（通し番号と版は進めてある）の、画像と範囲を残したチェックポイント。checkpoint と rollback が使う。
pub(crate) fn snapshot(
    next: &Project,
    id: String,
    name: Option<String>,
    restored_from: Option<String>,
) -> Checkpoint {
    // 操作のあとの project の画像と範囲を、複製して残す。seq と project_revision は、操作のあとの値（record_with が進めてある）。
    Checkpoint {
        id,
        image: next.image.clone(),
        name,
        project_revision: next.project_revision,
        regions: next.regions.clone(),
        restored_from,
        seq: next.last_seq,
    }
}

// 新しいチェックポイントの id と、影響する範囲（画像の全体）。rollback も使う。
pub(crate) fn planned(project: &Project) -> Result<Planned, Error> {
    // 画像の全体（左上 (0, 0)、幅と高さは画像のもの）。Bounds は Copy なので、tile_count に渡したあとも使える。
    let bbox = Bounds {
        height: project.image.height,
        width: project.image.width,
        x: 0,
        y: 0,
    };

    // 構造体を作って、成功として返す。next_id は、あふれたときだけ Err。
    Ok(Planned {
        id: next_id(&project.checkpoints)?,
        preview: RegionPreview {
            bbox,
            tiles: tile_count(bbox),
        },
    })
}

// 版と名前を確かめてから、新しい id と範囲を決める。dry-run と本番の両方が、同じ確かめを通る。
fn plan(project: &Project, request: &CheckpointRequest) -> Result<Planned, Error> {
    // 指定された版と、いまの版が合わなければ、ここで Err（終了コード4）。
    ensure_expected_revision(project, request.expected_revision)?;
    // as_deref は、Option<String> を Option<&str>（借りた文字）にする。
    check_name(request.name.as_deref())?;
    // 宣言 → 実行 → 戻り値の順を守るため、id の決定は planned に分けた。
    planned(project)
}

// 次の id。cp-0001、cp-0002… のうち、いちばん大きい番号に 1 を足す。チェックポイントは消さないので、番号は増える一方。
fn next_id(checkpoints: &[Checkpoint]) -> Result<String, Error> {
    // 番号の最大。iter は 1 つずつ借りて取り出す。filter_map は、番号を取り出せた（Some の）ものだけ残す。max は最大（空なら None）、unwrap_or(0) は、1 つも無ければ 0。
    let largest = checkpoints
        .iter()
        .filter_map(|checkpoint| checkpoint_number(&checkpoint.id))
        .max()
        .unwrap_or(0);
    // checked_add は、あふれたら None を返す足し算。ok_or_else は、None のときだけ Err を作る。
    let next = largest
        .checked_add(1)
        .ok_or_else(|| Error::Internal("チェックポイントの番号があふれました".to_string()))?;

    // {next:04} は、4 桁に満たなければ 0 で埋める（1 → 0001）。
    Ok(format!("cp-{next:04}"))
}

// 名前は、あれば、空白だけでなく、100 文字以下で、制御文字（改行など）を含まないこと。
fn check_name(name: Option<&str>) -> Result<(), Error> {
    // is_some_and は、Some のときだけ条件を調べる（None なら false）。trim は前後の空白を外す。chars().count() は、バイトではなく文字の数。char::is_control は、制御文字（改行など）か。
    let bad = name.is_some_and(|text| {
        text.trim().is_empty()
            || text.chars().count() > MAX_NAME_CHARS
            || text.chars().any(char::is_control)
    });
    // 名前が不正なら、入力の誤り（終了コード2）で抜ける。
    if bad {
        return Err(Error::InvalidInput(format!(
            "名前は 1 文字以上 {MAX_NAME_CHARS} 文字以下にしてください（空白だけ・改行などの制御文字は使えません）"
        )));
    }

    // 確かめ終えた。返す値は無い。
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{CheckpointRequest, checkpoint, checkpoint_preview};
    use crate::error::Error;
    use crate::store::{Checkpoint, ImageRef, LogLine, Project, ProjectReader, Region, Store};

    // 保存の偽物。呼ばれた段の記録と、書かれた行と project を持つ（region.rs のテストと同じ形）。
    #[derive(Default)]
    struct FakeStore {
        calls: Vec<&'static str>,
        lines: Vec<LogLine>,
        project: Option<Project>,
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
            self.calls.push("truncate");
            Ok(())
        }

        fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
            self.calls.push("log");
            self.lines.push(line.clone());
            Ok(())
        }

        fn commit(&mut self) -> Result<(), Error> {
            self.calls.push("commit");
            Ok(())
        }

        fn put_blob(&mut self, _hash: &str, _pixels: &[u8]) -> Result<(), Error> {
            self.calls.push("blob");
            Ok(())
        }

        fn write_project(&mut self, project: &Project) -> Result<(), Error> {
            self.calls.push("project");
            self.project = Some(project.clone());
            Ok(())
        }
    }

    fn image() -> ImageRef {
        ImageRef {
            blob: "image".to_string(),
            height: 300,
            width: 600,
        }
    }

    fn region(id: &str) -> Region {
        Region {
            feather: 1.0,
            id: id.to_string(),
            polygon: vec![(1.0, 1.0), (5.0, 1.0), (5.0, 5.0)],
        }
    }

    // 幅 600・高さ 300 の画像で、範囲 r1 を持つプロジェクト（版 7、通し番号 4）。
    fn stored() -> FakeStore {
        FakeStore {
            project: Some(Project {
                checkpoints: Vec::new(),
                image: image(),
                last_seq: 4,
                next_region: 2,
                project_revision: 7,
                regions: vec![region("r1")],
            }),
            ..FakeStore::default()
        }
    }

    fn request() -> CheckpointRequest {
        CheckpointRequest {
            expected_revision: None,
            name: Some("下書き".to_string()),
        }
    }

    #[test]
    fn いまの画像と範囲を_cp_0001_として残し版と通し番号が上がる() {
        let mut store = stored();

        let saved = checkpoint(&mut store, &request()).expect("残せる");

        assert_eq!(saved.id, "cp-0001");
        assert_eq!(saved.blob, "image");
        assert_eq!(saved.project_revision, 8);
        let project = store.project.expect("書かれている");
        assert_eq!((project.last_seq, project.project_revision), (5, 8));
        assert_eq!(
            project.checkpoints,
            [Checkpoint {
                id: "cp-0001".to_string(),
                image: image(),
                name: Some("下書き".to_string()),
                project_revision: 8,
                regions: vec![region("r1")],
                restored_from: None,
                seq: 5,
            }]
        );
        // 画像・範囲・次の範囲の番号は、そのまま。
        assert_eq!(project.image, image());
        assert_eq!(project.regions, [region("r1")]);
        assert_eq!(project.next_region, 2);
    }

    #[test]
    fn 画像は変わらないので_blob_は書かず_ログとプロジェクトだけ書く() {
        let mut store = stored();

        checkpoint(&mut store, &request()).expect("残せる");

        assert_eq!(store.calls, ["truncate", "log", "project"]);
    }

    #[test]
    fn ログの行は_id_と名前とそのときの画像と通し番号を持つ() {
        let mut store = stored();

        checkpoint(&mut store, &request()).expect("残せる");

        assert_eq!(
            store.lines,
            [LogLine::Checkpoint {
                id: "cp-0001".to_string(),
                image: image(),
                name: Some("下書き".to_string()),
                seq: 5,
            }]
        );
    }

    #[test]
    fn 続けて残すと_id_は増えて前のチェックポイントも残る() {
        let mut store = stored();
        let unnamed = CheckpointRequest {
            expected_revision: None,
            name: None,
        };

        checkpoint(&mut store, &request()).expect("残せる");
        let second = checkpoint(&mut store, &unnamed).expect("残せる");

        assert_eq!(second.id, "cp-0002");
        let ids: Vec<String> = store
            .project
            .expect("書かれている")
            .checkpoints
            .into_iter()
            .map(|checkpoint| checkpoint.id)
            .collect();
        assert_eq!(ids, ["cp-0001", "cp-0002"]);
    }

    #[test]
    fn 期待する版が違えば競合で何も書かない() {
        let mut store = stored();
        let stale = CheckpointRequest {
            expected_revision: Some(6),
            name: None,
        };

        let result = checkpoint(&mut store, &stale);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 名前が空白だけ_長すぎる_制御文字入りなら入力の誤りで何も書かない() {
        // repeat(n) は、文字を n 回くり返した String を作る。101 文字は、上限（100）を 1 つ超える。
        let too_long = "あ".repeat(101);
        // \n は改行、\u{7f} は DEL（制御文字）。as_str は、String を借りた文字（&str）にする。{bad:?} は、Debug の形で表示する（空白や改行が見える）。
        for bad in [" ", "", too_long.as_str(), "a\nb", "a\u{7f}b"] {
            let mut store = stored();
            let request = CheckpointRequest {
                expected_revision: None,
                name: Some(bad.to_string()),
            };

            let result = checkpoint(&mut store, &request);

            assert!(matches!(result, Err(Error::InvalidInput(_))), "{bad:?}");
            assert!(store.calls.is_empty());
        }
    }

    #[test]
    fn 名前は100文字ちょうどまで通る() {
        let mut store = stored();
        let request = CheckpointRequest {
            expected_revision: None,
            name: Some("あ".repeat(100)),
        };

        assert!(checkpoint(&mut store, &request).is_ok());
    }

    #[test]
    fn プロジェクトが無ければ対象なしになる() {
        let mut store = FakeStore::default();

        let result = checkpoint(&mut store, &request());

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn dry_run_は何も書かず_次の_id_と画像全体の_bbox_とタイルの数を返す() {
        let store = stored();

        let planned = checkpoint_preview(&store, &request()).expect("決められる");

        assert_eq!(planned.id, "cp-0001");
        let bbox = planned.preview.bbox;
        assert_eq!((bbox.x, bbox.y, bbox.width, bbox.height), (0, 0, 600, 300));
        // 256 四方のタイルが、横に 3 枚（0〜2）、縦に 2 枚（0〜1）。
        assert_eq!(planned.preview.tiles, 6);
        assert!(store.calls.is_empty());
    }

    #[test]
    fn dry_run_も版と名前を本番と同じに確かめる() {
        let store = stored();
        let stale = CheckpointRequest {
            expected_revision: Some(1),
            name: None,
        };
        let bad_name = CheckpointRequest {
            expected_revision: None,
            name: Some(String::new()),
        };

        assert!(matches!(
            checkpoint_preview(&store, &stale),
            Err(Error::Conflict(_))
        ));
        assert!(matches!(
            checkpoint_preview(&store, &bad_name),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn 番号があふれるなら内部エラーで何も書かない() {
        let mut store = stored();
        // as_mut は、Option の中身を、書き換える借り方で取り出す。if let は、Some のときだけ中に入る。
        // 番号が u64 の最大のチェックポイントがあると、次の番号（最大 + 1）があふれる。
        if let Some(project) = store.project.as_mut() {
            project.checkpoints.push(Checkpoint {
                id: format!("cp-{}", u64::MAX),
                image: image(),
                name: None,
                project_revision: 1,
                regions: Vec::new(),
                restored_from: None,
                seq: 1,
            });
        }

        let result = checkpoint(&mut store, &request());

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(store.calls.is_empty());
    }
}
