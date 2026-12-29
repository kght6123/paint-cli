use crate::error::Error;
use crate::export::{expected_len, verified_image};
// 結果の型は fill と同じ（blob・bbox とタイルの数・版）。
use crate::fill::{Filled, image_error};
use crate::record::{NewBlob, ensure_expected_revision, record};
use crate::region::RegionPreview;
use crate::store::{ImageRef, LogLine, Project, ProjectReader, Store};
use paint_domain::curve::curve_points;
use paint_domain::fill::{Rgba, fill_image};
use paint_domain::hash::blake3_hex;
use paint_domain::region::{Mask, Point, tile_count};
use paint_domain::stroke::stroke_mask;

// stroke の頼み方。points は曲線が通る点、widths は太さ（直径、px）、feather はぼかしの σ（px）。
pub struct Stroke {
    pub color: Rgba,
    pub expected_revision: Option<u64>,
    pub feather: f64,
    pub points: Vec<Point>,
    pub widths: Vec<f64>,
}

/// 線を引いて、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。線とぼかしの外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、点・太さ・feather が不正・計算の量が上限を超える・変わる所が画像に届かないとき（2）、保存に失敗したとき。
pub fn stroke(store: &mut (impl Store + ProjectReader), request: &Stroke) -> Result<Filled, Error> {
    let project = store.read_project()?;
    let (mask, preview) = plan(&project, request)?;
    let expected = expected_len(&project.image)?;
    let pixels = store.read_blob(&project.image.blob, expected)?;
    let image = verified_image(&project.image, pixels)?;
    let painted = fill_image(&image, &mask, request.color).map_err(image_error)?;
    let hash = blake3_hex(painted.pixels());
    let reference = ImageRef {
        blob: hash.clone(),
        height: project.image.height,
        width: project.image.width,
    };
    let line_image = reference.clone();
    let blobs = [NewBlob {
        hash: &hash,
        pixels: painted.pixels(),
    }];

    let next = record(store, &project, &blobs, reference, |seq| LogLine::Stroke {
        color: request.color,
        feather: request.feather,
        image: line_image,
        points: request.points.clone(),
        seq,
        widths: request.widths.clone(),
    })?;

    Ok(Filled {
        blob: hash,
        preview,
        project_revision: next.project_revision,
    })
}

/// 線を引いたときの bbox（ぼかしを含む）と触れるタイルの数だけを返す。blob は読まず、何も書かない。
/// # Errors
/// `stroke` と同じ（blob と書き込みの失敗を除く）。
pub fn stroke_preview(
    source: &impl ProjectReader,
    request: &Stroke,
) -> Result<RegionPreview, Error> {
    let project = source.read_project()?;
    let (_, preview) = plan(&project, request)?;

    Ok(preview)
}

// 版を確かめてから、線のマスクと bbox を作る。確かめは実行の文なので、let の並びとは別の関数に分ける。
fn plan(project: &Project, request: &Stroke) -> Result<(Mask, RegionPreview), Error> {
    ensure_expected_revision(project, request.expected_revision)?;

    shape(project, request)
}

// 点の数の上限と同じ点の連続は、曲線にする段で断る。マスクの bbox が無ければ、線が画像に届かない。
fn shape(project: &Project, request: &Stroke) -> Result<(Mask, RegionPreview), Error> {
    let line = curve_points(&request.points)?;
    let mask = stroke_mask(
        &line,
        &request.widths,
        request.feather,
        project.image.width,
        project.image.height,
    )?;
    let Some(bbox) = mask.bounds() else {
        return Err(Error::InvalidInput(
            "線が画像の外です（ぼかしの分を含めても画像に届きません）".to_string(),
        ));
    };

    Ok((
        mask,
        RegionPreview {
            bbox,
            tiles: tile_count(bbox),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::{Stroke, stroke, stroke_preview};
    use crate::error::Error;
    use crate::store::{ImageRef, LogLine, Project, ProjectReader, Store};
    use paint_domain::hash::blake3_hex;
    use std::cell::Cell;

    const WIDTH: u32 = 40;
    const HEIGHT: u32 = 20;
    const BACK: [u8; 4] = [50, 60, 70, 255];

    // 保存の偽物。blob（元の画素）を 1 つ持ち、書かれた blob・行・project と、呼ばれた段の順と、blob を読んだ回数を記録する。
    #[derive(Default)]
    struct FakeStore {
        blob: Vec<u8>,
        blob_reads: Cell<u32>,
        calls: Vec<&'static str>,
        lines: Vec<LogLine>,
        project: Option<Project>,
        put: Vec<(String, Vec<u8>)>,
    }

    impl ProjectReader for FakeStore {
        fn read_blob(&self, _hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
            self.blob_reads.set(self.blob_reads.get() + 1);
            Ok(self.blob.clone())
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

        fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error> {
            self.calls.push("blob");
            self.put.push((hash.to_string(), pixels.to_vec()));
            Ok(())
        }

        fn write_project(&mut self, project: &Project) -> Result<(), Error> {
            self.calls.push("project");
            self.project = Some(project.clone());
            Ok(())
        }
    }

    // 全部が不透明な (50, 60, 70) の画像のプロジェクト。版 3、通し番号 2。
    fn stored() -> FakeStore {
        let blob = BACK.repeat((WIDTH * HEIGHT) as usize);
        FakeStore {
            project: Some(Project {
                checkpoints: Vec::new(),
                image: ImageRef {
                    blob: blake3_hex(&blob),
                    height: HEIGHT,
                    width: WIDTH,
                },
                last_seq: 2,
                next_region: 1,
                project_revision: 3,
                regions: Vec::new(),
            }),
            blob,
            ..FakeStore::default()
        }
    }

    // y = 10 を、x = 8 から 32 まで引く、太さ 4 の赤い線。
    fn red() -> Stroke {
        Stroke {
            color: [255, 0, 0, 255],
            expected_revision: None,
            feather: 0.0,
            points: vec![(8.0, 10.0), (32.0, 10.0)],
            widths: vec![4.0],
        }
    }

    fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
        let at = ((y * WIDTH + x) * 4) as usize;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    #[test]
    fn 線を引くと_blob_ログ_project_の順に書き画像は新しい_blob_になる() {
        let mut store = stored();

        let drawn = stroke(&mut store, &red()).expect("引ける");

        assert_eq!(store.calls, ["truncate", "blob", "log", "project"]);
        let project = store.project.expect("書かれている");
        assert_eq!((project.last_seq, project.project_revision), (3, 4));
        assert_eq!(drawn.project_revision, 4);
        assert_eq!(project.image.blob, drawn.blob);
    }

    #[test]
    fn 線の中は塗った色で線の外の画素は元のバイトのまま() {
        let mut store = stored();

        stroke(&mut store, &red()).expect("引ける");

        let (_, pixels) = store.put.first().expect("blob が書かれた").clone();
        assert_eq!(pixel(&pixels, 20, 9), [255, 0, 0, 255]);
        assert_eq!(pixel(&pixels, 20, 10), [255, 0, 0, 255]);
        for (x, y) in [(20, 7), (20, 12), (2, 10), (38, 10), (0, 0), (39, 19)] {
            assert_eq!(pixel(&pixels, x, y), BACK, "({x}, {y})");
        }
    }

    #[test]
    fn ログの行は元の点と太さと色とぼかしと結果の画像と通し番号を持つ() {
        let mut store = stored();

        let drawn = stroke(&mut store, &red()).expect("引ける");

        assert_eq!(
            store.lines,
            [LogLine::Stroke {
                color: [255, 0, 0, 255],
                feather: 0.0,
                image: ImageRef {
                    blob: drawn.blob,
                    height: HEIGHT,
                    width: WIDTH,
                },
                points: vec![(8.0, 10.0), (32.0, 10.0)],
                seq: 3,
                widths: vec![4.0],
            }]
        );
    }

    #[test]
    fn 結果の範囲はぼかしを含む_bbox_とタイルの数() {
        let mut store = stored();
        let request = Stroke {
            feather: 1.0,
            ..red()
        };

        let drawn = stroke(&mut store, &request).expect("引ける");

        // 線を囲む四角は x 5〜34、y 7〜12（縁の被覆率を数える 1 画素の余白つき）。ぼかしの半径 3 だけ広がる。
        let bbox = drawn.preview.bbox;
        assert_eq!((bbox.x, bbox.y, bbox.width, bbox.height), (2, 4, 35, 11));
        assert_eq!(drawn.preview.tiles, 1);
    }

    #[test]
    fn 不正な点と太さとぼかしは入力の誤りで何も書かず_blob_も読まない() {
        let bad = [
            Stroke {
                points: vec![(1.0, 1.0), (1.0, 1.0), (9.0, 9.0)],
                ..red()
            },
            Stroke {
                points: vec![(1.0, 1.0); 1001],
                ..red()
            },
            Stroke {
                widths: vec![0.0],
                ..red()
            },
            Stroke {
                widths: vec![1001.0],
                ..red()
            },
            Stroke {
                widths: vec![-1.0],
                ..red()
            },
            Stroke {
                points: vec![(5.0, 5.0)],
                widths: vec![2.0, 3.0],
                ..red()
            },
            Stroke {
                feather: -1.0,
                ..red()
            },
        ];

        for request in bad {
            let mut store = stored();

            let result = stroke(&mut store, &request);

            assert!(matches!(result, Err(Error::InvalidInput(_))));
            assert!(store.calls.is_empty());
            assert_eq!(store.blob_reads.get(), 0);
        }
    }

    #[test]
    fn 線が画像に届かなければ入力の誤りで何も書かない() {
        let mut store = stored();
        let request = Stroke {
            points: vec![(500.0, 500.0), (600.0, 500.0)],
            ..red()
        };

        let result = stroke(&mut store, &request);

        assert!(matches!(result, Err(Error::InvalidInput(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 期待する版が違えば競合で何も書かず_blob_も読まない() {
        let mut store = stored();
        let request = Stroke {
            expected_revision: Some(9),
            ..red()
        };

        let result = stroke(&mut store, &request);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
        assert_eq!(store.blob_reads.get(), 0);
    }

    #[test]
    fn blob_の中身がハッシュと違えば何も書かない() {
        let mut store = stored();
        store.blob[0] ^= 1;

        let result = stroke(&mut store, &red());

        assert!(matches!(result, Err(Error::HashMismatch(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn プロジェクトが無ければ対象なし() {
        let mut store = FakeStore::default();

        let result = stroke(&mut store, &red());

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn プレビューは_blob_を読まず何も書かずに_bbox_とタイルの数を返す() {
        let store = stored();

        let preview = stroke_preview(&store, &red()).expect("返る");

        assert_eq!((preview.bbox.x, preview.bbox.width), (5, 29));
        assert_eq!(preview.tiles, 1);
        assert_eq!(store.blob_reads.get(), 0);
        assert!(store.calls.is_empty());
    }

    #[test]
    fn プレビューも不正な頼み方と違う版と届かない線は断る() {
        let store = stored();
        let wrong_revision = Stroke {
            expected_revision: Some(9),
            ..red()
        };
        let outside = Stroke {
            points: vec![(500.0, 500.0)],
            ..red()
        };
        let no_width = Stroke {
            widths: vec![0.0],
            ..red()
        };

        assert!(matches!(
            stroke_preview(&store, &wrong_revision),
            Err(Error::Conflict(_))
        ));
        assert!(matches!(
            stroke_preview(&store, &outside),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            stroke_preview(&store, &no_width),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn 半透明の線が自分と重なっても重なった所は濃くならない() {
        let mut once = stored();
        let mut twice = stored();
        // 太さ 3 の線の縁（y = 11 の画素）の被覆率は 0.5。足し合わせるなら 2 回で 1.0 になる。
        let there = Stroke {
            color: [255, 0, 0, 128],
            widths: vec![3.0],
            ..red()
        };
        // 右へ行って、同じ道を戻る線。
        let back = Stroke {
            color: [255, 0, 0, 128],
            points: vec![(8.0, 10.0), (32.0, 10.0), (8.5, 10.0)],
            widths: vec![3.0],
            ..red()
        };

        stroke(&mut once, &there).expect("引ける");
        stroke(&mut twice, &back).expect("引ける");

        let (_, a) = once.put.first().expect("blob").clone();
        let (_, b) = twice.put.first().expect("blob").clone();
        assert_eq!(pixel(&a, 20, 11), pixel(&b, 20, 11));
        assert_ne!(pixel(&a, 20, 11), pixel(&a, 20, 10));
        assert_ne!(pixel(&a, 20, 11), BACK);
    }
}
