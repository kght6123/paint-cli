use crate::error::Error;
use crate::fill::{Filled, Target, apply_to_region, image_error, preview_in_project};
use crate::region::RegionPreview;
use crate::store::{LogLine, ProjectReader, Store};
use paint_domain::clone::{CloneError, Flip, check_clone, clone_image};
use paint_domain::region::Point;

// clone の頼み方。source の点が dest の点に重なるように写す（rotate と flip の中心も dest）。rotate は度（−360〜360、画面で見て時計回りが正）。
pub struct CloneRequest {
    pub dest: Point,
    pub expected_revision: Option<u64>,
    pub flip: Flip,
    pub region: String,
    pub rotate: f64,
    pub source: Point,
}

/// 範囲の窓に、絵の別の場所を回したり裏返したりして写して、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。範囲の外とぼかしの外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob か範囲が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、source・dest・rotate が不正なとき、範囲を元の側に移した四角が画像と重ならないとき（2）、project.json が壊れているとき（1）、保存に失敗したとき。
pub fn clone_region(
    store: &mut (impl Store + ProjectReader),
    request: &CloneRequest,
) -> Result<Filled, Error> {
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };

    apply_to_region(
        store,
        target,
        None,
        |image, mask| {
            clone_image(
                image,
                mask,
                request.source,
                request.dest,
                request.rotate,
                request.flip,
            )
            .map_err(clone_error)
        },
        |image, region, seq| LogLine::Clone {
            dest: request.dest,
            flip: request.flip,
            image,
            region,
            rotate: request.rotate,
            seq,
            source: request.source,
        },
    )
}

/// 写したときの bbox（ぼかしを含む）と触れるタイルの数だけを返す。blob は読まず、何も書かない。
/// # Errors
/// `clone_region` と同じ（blob と書き込みの失敗を除く）。
pub fn clone_preview(
    source: &impl ProjectReader,
    request: &CloneRequest,
) -> Result<RegionPreview, Error> {
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };
    let project = source.read_project()?;
    let preview = preview_in_project(&project, target)?;

    // 本番と同じ確かめ。画像は作らない。窓は bbox（本番のマスクの値のある範囲と同じ）。
    check_clone(
        Some(preview.bbox),
        (project.image.width, project.image.height),
        request.source,
        request.dest,
        request.rotate,
        request.flip,
    )
    .map_err(clone_error)?;

    Ok(preview)
}

/// `flip` の名前（`none`・`horizontal`・`vertical`）。ログと標準出力の JSON が使う。
#[must_use]
pub fn flip_name(flip: Flip) -> &'static str {
    match flip {
        Flip::Horizontal => "horizontal",
        Flip::None => "none",
        Flip::Vertical => "vertical",
    }
}

/// 名前（`none`・`horizontal`・`vertical`）から `flip` を作る。知らない名前は `None`。
#[must_use]
pub fn parse_flip(name: &str) -> Option<Flip> {
    match name {
        "horizontal" => Some(Flip::Horizontal),
        "none" => Some(Flip::None),
        "vertical" => Some(Flip::Vertical),
        _ => None,
    }
}

// 頼み方の誤りは入力の誤り（終了コード 2）。画像を作れなかったのは内部エラー。
fn clone_error(error: CloneError) -> Error {
    match error {
        CloneError::Image(inner) => image_error(inner),
        CloneError::NoOverlap => Error::InvalidInput(
            "写す元が画像と重なりません（範囲を --source の側へ移した四角が、画像の外です）"
                .to_string(),
        ),
        CloneError::NotFinite => Error::InvalidInput(
            "--source と --dest と --rotate は有限の数にしてください".to_string(),
        ),
        CloneError::RotateOutOfRange => {
            Error::InvalidInput("--rotate は -360 以上 360 以下にしてください".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CloneRequest, clone_preview, clone_region, flip_name, parse_flip};
    use crate::error::Error;
    use crate::op::tests::{MemoryStore, region_op, stored};
    use crate::patch::{PatchSelf, patch_self};
    use crate::store::{LogLine, ProjectReader};
    use paint_domain::clone::Flip;

    // 4×3 の画像に、範囲 r1（ぼかし 0.5 の四角）を足した保存先。
    fn with_region() -> MemoryStore {
        let mut store = stored();
        crate::op::run_op(&mut store, &region_op(Some("r1"))).expect("範囲");
        store
    }

    // 窓を、左へ 1 画素の所から写す頼み方（回転も反転もなし。patch の offset (-1, 0) と同じ）。
    fn request() -> CloneRequest {
        CloneRequest {
            dest: (1.0, 0.0),
            expected_revision: None,
            flip: Flip::None,
            region: "r1".to_string(),
            rotate: 0.0,
            source: (0.0, 0.0),
        }
    }

    fn pixels(store: &MemoryStore) -> Vec<u8> {
        let image = store.read_project().expect("読める").image;
        store.blobs.get(&image.blob).expect("blob がある").clone()
    }

    #[test]
    fn 写すと画像は新しい_blob_になりログに_clone_の行が1つ増え版が上がる() {
        let mut store = with_region();
        let before = store.read_project().expect("読める");

        let done = clone_region(&mut store, &request()).expect("写せる");

        let after = store.read_project().expect("読める");
        assert_eq!(after.project_revision, before.project_revision + 1);
        assert_eq!(after.image.blob, done.blob);
        assert_ne!(after.image.blob, before.image.blob);
        assert_eq!(
            store.lines.last(),
            Some(&LogLine::Clone {
                dest: (1.0, 0.0),
                flip: Flip::None,
                image: after.image,
                region: "r1".to_string(),
                rotate: 0.0,
                seq: before.last_seq + 1,
                source: (0.0, 0.0),
            })
        );
    }

    #[test]
    fn 回転も反転もなく差が整数なら_patch_self_と同じ画像になる() {
        let mut by_clone = with_region();
        let mut by_patch = with_region();
        let copy = PatchSelf {
            expected_revision: None,
            offset: (-1, 0),
            region: "r1".to_string(),
        };

        clone_region(&mut by_clone, &request()).expect("写せる");
        patch_self(&mut by_patch, &copy).expect("写せる");

        assert_eq!(pixels(&by_clone), pixels(&by_patch));
        assert_eq!(by_clone.lines.len(), by_patch.lines.len());
    }

    #[test]
    fn 不正な頼み方と画像の外を写す頼み方は入力の誤りで何も書かない() {
        let store = with_region();
        let bad = [
            CloneRequest {
                rotate: 361.0,
                ..request()
            },
            CloneRequest {
                rotate: f64::NAN,
                ..request()
            },
            CloneRequest {
                source: (f64::INFINITY, 0.0),
                ..request()
            },
            CloneRequest {
                dest: (0.0, f64::NAN),
                ..request()
            },
            // 窓を元の側へ 100 画素ずらすと、画像の外になる。
            CloneRequest {
                source: (101.0, 0.0),
                ..request()
            },
        ];

        for request in bad {
            let mut tried = store.clone();

            let result = clone_region(&mut tried, &request);

            assert!(matches!(result, Err(Error::InvalidInput(_))));
            assert_eq!(tried, store);
        }
    }

    #[test]
    fn 知らない範囲は対象なし_違う版は競合で何も書かない() {
        let store = with_region();
        let unknown = CloneRequest {
            region: "r9".to_string(),
            ..request()
        };
        let wrong = CloneRequest {
            expected_revision: Some(99),
            ..request()
        };
        let mut tried = store.clone();

        assert!(matches!(
            clone_region(&mut tried, &unknown),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            clone_region(&mut tried, &wrong),
            Err(Error::Conflict(_))
        ));
        assert_eq!(tried, store);
    }

    #[test]
    fn プレビューは何も書かずに本番と同じ_bbox_とタイルの数を返す() {
        let store = with_region();
        let mut written = store.clone();

        let preview = clone_preview(&store, &request()).expect("返る");
        let done = clone_region(&mut written, &request()).expect("写せる");

        assert_eq!(preview, done.preview);
        assert_eq!(store, with_region());
    }

    #[test]
    fn プレビューも本番と同じ誤りを断る() {
        let store = with_region();
        let range = CloneRequest {
            rotate: -361.0,
            ..request()
        };
        let outside = CloneRequest {
            source: (101.0, 0.0),
            ..request()
        };
        let unknown = CloneRequest {
            region: "r9".to_string(),
            ..request()
        };
        let wrong = CloneRequest {
            expected_revision: Some(99),
            ..request()
        };

        assert!(matches!(
            clone_preview(&store, &range),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            clone_preview(&store, &outside),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            clone_preview(&store, &unknown),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            clone_preview(&store, &wrong),
            Err(Error::Conflict(_))
        ));
    }

    #[test]
    fn 反転の名前は_none_horizontal_vertical_で行き来できる() {
        for flip in [Flip::None, Flip::Horizontal, Flip::Vertical] {
            assert_eq!(parse_flip(flip_name(flip)), Some(flip));
        }
        assert_eq!(parse_flip("both"), None);
        assert_eq!(parse_flip("Horizontal"), None);
    }
}
