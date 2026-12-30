// smudge コマンドのユースケース。線に沿って色を引きのばし、新しい画像（blob）にする。
// 計算は paint-domain の smudge_image。画像を作らない確かめと bbox は smudge_reach（本番と --dry-run が同じ関数を通る）。
use crate::error::Error;
use crate::export::{expected_len, verified_image};
use crate::fill::{Filled, image_error};
use crate::record::{NewBlob, ensure_expected_revision, record};
use crate::region::RegionPreview;
use crate::store::{ImageRef, LogLine, Project, ProjectReader, Store};
use paint_domain::hash::blake3_hex;
use paint_domain::region::{Point, tile_count};
use paint_domain::smudge::{MAX_WIDTH, MIN_WIDTH, SmudgeError, smudge_image, smudge_reach};

// smudge の頼み方。points は筆が通る点（2 個以上）、width は筆の直径（px）、strength は運ぶ色の残りやすさ（0 より大きく 1 以下）。
pub struct Smudge {
    pub expected_revision: Option<u64>,
    pub points: Vec<Point>,
    pub strength: f64,
    pub width: f64,
}

/// 線に沿って色を引きのばして、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。筆の半径の外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、点・太さ・strength が不正・計算の量が上限を超える・変わる所が画像に届かないとき（2）、保存に失敗したとき。
pub fn smudge(store: &mut (impl Store + ProjectReader), request: &Smudge) -> Result<Filled, Error> {
    let project = store.read_project()?;
    let preview = plan(&project, request)?;
    let expected = expected_len(&project.image)?;
    let pixels = store.read_blob(&project.image.blob, expected)?;
    let image = verified_image(&project.image, pixels)?;
    let smeared = smudge_image(&image, &request.points, request.width, request.strength)
        .map_err(smudge_error)?;
    let hash = blake3_hex(smeared.pixels());
    let reference = ImageRef {
        blob: hash.clone(),
        height: project.image.height,
        width: project.image.width,
    };
    let line_image = reference.clone();
    let blobs = [NewBlob {
        hash: &hash,
        pixels: smeared.pixels(),
    }];

    let next = record(store, &project, &blobs, reference, |seq| LogLine::Smudge {
        image: line_image,
        points: request.points.clone(),
        seq,
        strength: request.strength,
        width: request.width,
    })?;

    Ok(Filled {
        blob: hash,
        preview,
        project_revision: next.project_revision,
    })
}

/// 変わりうる所の bbox と触れるタイルの数だけを返す。blob は読まず、画像は作らず、何も書かない。上限の判定は本番と同じ。
/// bbox は、線を囲む四角に筆の半径を足して画像に切ったもの（本番の bbox と同じ）。
/// # Errors
/// `smudge` と同じ（blob と書き込みの失敗を除く）。
pub fn smudge_preview(
    source: &impl ProjectReader,
    request: &Smudge,
) -> Result<RegionPreview, Error> {
    let project = source.read_project()?;

    plan(&project, request)
}

// 版を確かめてから、bbox を作る。確かめは実行の文なので、let の並びとは別の関数に分ける。
fn plan(project: &Project, request: &Smudge) -> Result<RegionPreview, Error> {
    ensure_expected_revision(project, request.expected_revision)?;

    shape(project, request)
}

// 入力の確かめ（点・太さ・strength・計算の量）と bbox。bbox が無ければ、変わる所が画像に届かない。
fn shape(project: &Project, request: &Smudge) -> Result<RegionPreview, Error> {
    let size = (project.image.width, project.image.height);
    let reach = smudge_reach(&request.points, request.width, request.strength, size)
        .map_err(smudge_error)?;
    let Some(bbox) = reach else {
        return Err(Error::InvalidInput(
            "筆が画像の外です（筆の半径を含めても画像に届きません）".to_string(),
        ));
    };

    Ok(RegionPreview {
        bbox,
        tiles: tile_count(bbox),
    })
}

// 計算の誤りを、usecase の誤りにする。入力の誤りは終了コード 2、画像を作れないのは内部エラー（1）。
fn smudge_error(error: SmudgeError) -> Error {
    match error {
        SmudgeError::Curve(inner) => Error::from(inner),
        SmudgeError::Image(inner) => image_error(inner),
        SmudgeError::StrengthOutOfRange => {
            Error::InvalidInput("--strength は 0 より大きく 1 以下にしてください".to_string())
        }
        SmudgeError::TooHeavy => Error::InvalidInput("筆の計算が大きすぎます".to_string()),
        SmudgeError::WidthOutOfRange => Error::InvalidInput(format!(
            "--width は {MIN_WIDTH} 以上 {MAX_WIDTH} 以下にしてください"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::{Smudge, smudge, smudge_preview};
    use crate::error::Error;
    use crate::init::init;
    use crate::op::tests::MemoryStore;
    use crate::store::{ImageRef, LogLine, ProjectReader};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;

    const WIDTH: u32 = 60;
    const HEIGHT: u32 = 21;
    const RED: [u8; 4] = [200, 30, 30, 255];
    const BLUE: [u8; 4] = [30, 30, 200, 255];

    // 左の 12 列が赤、残りが青の画像で init した保存先（版 2）。
    fn stored() -> MemoryStore {
        let mut store = MemoryStore::default();
        init(&mut store, "test", &split(RED, BLUE)).expect("init できる");
        store
    }

    fn split(left: [u8; 4], right: [u8; 4]) -> Image {
        let pixels = (0..HEIGHT)
            .flat_map(|_| (0..WIDTH).map(|x| if x < 12 { left } else { right }))
            .flatten()
            .collect();
        Image::new(WIDTH, HEIGHT, pixels).expect("作れる")
    }

    // 赤と青の境目（x = 12）を、y = 10 で右へなでる。
    fn request() -> Smudge {
        Smudge {
            expected_revision: None,
            points: vec![(10.5, 10.5), (45.5, 10.5)],
            strength: 0.9,
            width: 6.0,
        }
    }

    fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
        let at = ((y * WIDTH + x) * 4) as usize;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    fn current(store: &MemoryStore) -> Vec<u8> {
        let image = store.read_project().expect("読める").image;
        store.blobs.get(&image.blob).expect("blob がある").clone()
    }

    #[test]
    fn 引きのばすと新しい_blob_が書かれ_project_は版と通し番号が進む() {
        let mut store = stored();
        let before = store.read_project().expect("読める");

        let done = smudge(&mut store, &request()).expect("引きのばせる");

        let project = store.read_project().expect("読める");
        assert_eq!(project.project_revision, before.project_revision + 1);
        assert_eq!(project.last_seq, before.last_seq + 1);
        assert_eq!(project.image.blob, done.blob);
        assert_eq!(done.project_revision, project.project_revision);
        assert_ne!(done.blob, before.image.blob);
        assert_eq!(blake3_hex(&current(&store)), done.blob);
    }

    #[test]
    fn 色は右へ運ばれ筆の半径の外の画素は元のバイトのまま() {
        let mut store = stored();
        let before = current(&store);

        smudge(&mut store, &request()).expect("引きのばせる");

        let after = current(&store);
        // 赤が右へ運ばれて、青だった所が赤に寄る。
        assert_ne!(pixel(&after, 30, 10), BLUE);
        assert_eq!(pixel(&after, 30, 10)[3], 255);
        // 筆（直径 6、半径 3）の通り道の外は、1 画素も変わらない。
        for (x, y) in [(30, 5), (30, 15), (0, 0), (59, 20), (50, 10), (5, 10)] {
            assert_eq!(pixel(&after, x, y), pixel(&before, x, y), "({x}, {y})");
        }
    }

    #[test]
    fn 一色の上では_blob_まで同じで版だけが進む() {
        let mut store = MemoryStore::default();
        init(&mut store, "test", &split(RED, RED)).expect("init できる");
        let before = store.read_project().expect("読める");

        let done = smudge(&mut store, &request()).expect("引きのばせる");

        assert_eq!(done.blob, before.image.blob);
        assert_eq!(done.project_revision, before.project_revision + 1);
    }

    #[test]
    fn ログの行は元の点と太さと_strength_と結果の画像と通し番号を持つ() {
        let mut store = stored();
        let done = smudge(&mut store, &request()).expect("引きのばせる");

        assert_eq!(
            store.lines.last(),
            Some(&LogLine::Smudge {
                image: ImageRef {
                    blob: done.blob,
                    height: HEIGHT,
                    width: WIDTH,
                },
                points: vec![(10.5, 10.5), (45.5, 10.5)],
                seq: 2,
                strength: 0.9,
                width: 6.0,
            })
        );
    }

    #[test]
    fn 結果の範囲は線を囲む四角に筆の半径を足して画像に切ったもの() {
        let mut store = stored();

        let done = smudge(&mut store, &request()).expect("引きのばせる");

        // x は 10〜45 に切り下がり、半径 3 を足して 7〜48（幅 42）。y は 10 ± 3 で 7〜13（高さ 7）。
        let bbox = done.preview.bbox;
        assert_eq!((bbox.x, bbox.y, bbox.width, bbox.height), (7, 7, 42, 7));
        assert_eq!(done.preview.tiles, 1);
    }

    #[test]
    fn 不正な点と太さと_strength_は入力の誤りで何も書かない() {
        let bad = [
            Smudge {
                points: vec![(1.0, 1.0)],
                ..request()
            },
            Smudge {
                points: vec![(1.0, 1.0); 1001],
                ..request()
            },
            Smudge {
                points: vec![(1.0, 1.0), (1.0, 1.0), (9.0, 9.0)],
                ..request()
            },
            Smudge {
                width: 0.5,
                ..request()
            },
            Smudge {
                width: 501.0,
                ..request()
            },
            Smudge {
                strength: 0.0,
                ..request()
            },
            Smudge {
                strength: 1.5,
                ..request()
            },
            Smudge {
                strength: f64::NAN,
                ..request()
            },
            // 太さ 500 で長い線は、計算の量が 2^30 を超える。
            Smudge {
                points: vec![(0.0, 5.0), (5000.0, 5.0)],
                width: 500.0,
                ..request()
            },
        ];

        for request in bad {
            let mut store = stored();
            let untouched = store.clone();

            let result = smudge(&mut store, &request);

            assert!(matches!(result, Err(Error::InvalidInput(_))));
            assert_eq!(store, untouched);
        }
    }

    #[test]
    fn 筆が画像に届かなければ入力の誤りで何も書かない() {
        let mut store = stored();
        let untouched = store.clone();
        let request = Smudge {
            points: vec![(500.0, 500.0), (600.0, 500.0)],
            ..request()
        };

        let result = smudge(&mut store, &request);

        assert!(matches!(result, Err(Error::InvalidInput(_))));
        assert_eq!(store, untouched);
    }

    #[test]
    fn 期待する版が違えば競合で何も書かない() {
        let mut store = stored();
        let untouched = store.clone();
        let request = Smudge {
            expected_revision: Some(99),
            ..request()
        };

        let result = smudge(&mut store, &request);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert_eq!(store, untouched);
    }

    #[test]
    fn blob_の中身がハッシュと違えば何も書かない() {
        let mut store = stored();
        let name = store.read_project().expect("読める").image.blob;
        store.blobs.get_mut(&name).expect("blob がある")[0] ^= 1;
        let untouched = store.clone();

        let result = smudge(&mut store, &request());

        assert!(matches!(result, Err(Error::HashMismatch(_))));
        assert_eq!(store, untouched);
    }

    #[test]
    fn プロジェクトが無ければ対象なし() {
        let mut store = MemoryStore::default();

        let result = smudge(&mut store, &request());

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn プレビューは_blob_を読まず何も書かずに本番と同じ_bbox_を返す() {
        let mut store = stored();
        // blob を消しても、プレビューは通る（読まない）。
        let name = store.read_project().expect("読める").image.blob;
        let blob = store.blobs.remove(&name).expect("blob がある");
        let untouched = store.clone();

        let preview = smudge_preview(&store, &request()).expect("返る");

        assert_eq!(store, untouched);
        store.blobs.insert(name, blob);
        let done = smudge(&mut store, &request()).expect("引きのばせる");
        assert_eq!(preview, done.preview);
    }

    #[test]
    fn プレビューも不正な頼み方と違う版と届かない筆は本番と同じ種類で断る() {
        let store = stored();
        let wrong_revision = Smudge {
            expected_revision: Some(99),
            ..request()
        };
        let outside = Smudge {
            points: vec![(500.0, 500.0), (600.0, 500.0)],
            ..request()
        };
        let heavy = Smudge {
            points: vec![(0.0, 5.0), (5000.0, 5.0)],
            width: 500.0,
            ..request()
        };
        let weak = Smudge {
            strength: 0.0,
            ..request()
        };

        assert!(matches!(
            smudge_preview(&store, &wrong_revision),
            Err(Error::Conflict(_))
        ));
        for bad in [outside, heavy, weak] {
            assert!(matches!(
                smudge_preview(&store, &bad),
                Err(Error::InvalidInput(_))
            ));
        }
    }
}
