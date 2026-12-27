use crate::error::Error;
use crate::record::{ensure_expected_revision, record_with_regions};
use crate::store::{LogLine, Project, ProjectReader, Region, Store};
use paint_domain::region::{Bounds, Point, region_bounds, tile_count};

pub struct RegionAdd {
    pub expected_revision: Option<u64>,
    pub feather: f64,
    pub polygon: Vec<Point>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegionPreview {
    pub bbox: Bounds,
    pub tiles: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RegionAdded {
    pub preview: RegionPreview,
    pub project_revision: u64,
    pub region_id: String,
}

/// 範囲を足す。保存の順番は `record_with_regions` のとおり（画像は変わらないので blob は書かない）。project_revision と last_seq は上がる。
/// # Errors
/// プロジェクトが無いとき（3）、`expected_revision` が違うとき（4）、多角形か feather が不正・画像の外・大きすぎるとき（2）、保存に失敗したとき。
pub fn region_add(
    store: &mut (impl Store + ProjectReader),
    request: &RegionAdd,
) -> Result<RegionAdded, Error> {
    let project = store.read_project()?;
    let preview = plan(&project, request)?;
    let region = Region {
        feather: request.feather,
        id: next_region_id(&project.regions)?,
        polygon: request.polygon.clone(),
    };
    let mut regions = project.regions.clone();
    regions.push(region.clone());
    let line = region.clone();

    let next = record_with_regions(
        store,
        &project,
        &[],
        project.image.clone(),
        regions,
        |seq| LogLine::RegionAdd { region: line, seq },
    )?;

    Ok(RegionAdded {
        preview,
        project_revision: next.project_revision,
        region_id: region.id,
    })
}

/// 範囲を足したときの bbox（ぼかしの分を含む）と、触れるタイルの数だけを返す。何も書かない。
/// # Errors
/// `region_add` と同じ（書き込みの失敗を除く）。
pub fn region_preview(
    source: &impl ProjectReader,
    request: &RegionAdd,
) -> Result<RegionPreview, Error> {
    let project = source.read_project()?;

    plan(&project, request)
}

fn next_region_id(regions: &[Region]) -> Result<String, Error> {
    let largest = regions
        .iter()
        .filter_map(|region| region.id.strip_prefix('r')?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    let next = largest
        .checked_add(1)
        .ok_or_else(|| Error::Internal("範囲の番号があふれました".to_string()))?;

    Ok(format!("r{next}"))
}

fn plan(project: &Project, request: &RegionAdd) -> Result<RegionPreview, Error> {
    ensure_expected_revision(project, request.expected_revision)?;
    preview(project, request)
}

fn preview(project: &Project, request: &RegionAdd) -> Result<RegionPreview, Error> {
    let bounds = region_bounds(
        &request.polygon,
        request.feather,
        project.image.width,
        project.image.height,
    )?;
    let Some(bbox) = bounds else {
        return Err(Error::InvalidInput(
            "範囲が画像の外です（多角形が、ぼかしの分を含めても画像に届きません）".to_string(),
        ));
    };

    Ok(RegionPreview {
        bbox,
        tiles: tile_count(bbox),
    })
}

#[cfg(test)]
mod tests {
    use super::{RegionAdd, region_add, region_preview};
    use crate::error::Error;
    use crate::store::{ImageRef, LogLine, Project, ProjectReader, Region, Store};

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

    fn project_with(regions: Vec<Region>) -> Project {
        Project {
            image: ImageRef {
                blob: "image".to_string(),
                height: 600,
                width: 1000,
            },
            last_seq: 4,
            project_revision: 7,
            regions,
        }
    }

    fn stored(regions: Vec<Region>) -> FakeStore {
        FakeStore {
            project: Some(project_with(regions)),
            ..FakeStore::default()
        }
    }

    fn region(id: &str) -> Region {
        Region {
            feather: 1.0,
            id: id.to_string(),
            polygon: vec![(1.0, 1.0), (5.0, 1.0), (5.0, 5.0)],
        }
    }

    fn request() -> RegionAdd {
        RegionAdd {
            expected_revision: None,
            feather: 2.0,
            polygon: vec![
                (100.0, 100.0),
                (400.0, 100.0),
                (400.0, 300.0),
                (100.0, 300.0),
            ],
        }
    }

    #[test]
    fn 範囲を足すと_id_は_r1_で版と通し番号が上がる() {
        let mut store = stored(Vec::new());

        let added = region_add(&mut store, &request()).expect("足せる");

        assert_eq!(added.region_id, "r1");
        assert_eq!(added.project_revision, 8);
        let project = store.project.expect("書かれている");
        assert_eq!((project.last_seq, project.project_revision), (5, 8));
        assert_eq!(project.regions.len(), 1);
        assert_eq!(project.regions[0].id, "r1");
        assert_eq!(project.regions[0].polygon, request().polygon);
        assert_eq!(project.regions[0].feather, 2.0);
    }

    #[test]
    fn 画像は変わらないので_blob_は書かず_ログとプロジェクトだけ書く() {
        let mut store = stored(Vec::new());

        region_add(&mut store, &request()).expect("足せる");

        assert_eq!(store.calls, ["truncate", "log", "project"]);
        assert_eq!(
            store.project.expect("書かれている").image,
            project_with(Vec::new()).image
        );
    }

    #[test]
    fn ログの行は通し番号と範囲の全部を持つ() {
        let mut store = stored(Vec::new());

        region_add(&mut store, &request()).expect("足せる");

        assert_eq!(
            store.lines,
            [LogLine::RegionAdd {
                region: Region {
                    feather: 2.0,
                    id: "r1".to_string(),
                    polygon: request().polygon,
                },
                seq: 5
            }]
        );
    }

    #[test]
    fn id_は既にある番号の最大に1を足す() {
        let mut store = stored(vec![region("r1"), region("r5"), region("rx"), region("a9")]);

        let added = region_add(&mut store, &request()).expect("足せる");

        assert_eq!(added.region_id, "r6");
        assert_eq!(store.project.expect("書かれている").regions.len(), 5);
    }

    #[test]
    fn 二つめの範囲は_r2_になり一つめも残る() {
        let mut store = stored(Vec::new());

        region_add(&mut store, &request()).expect("足せる");
        let second = region_add(&mut store, &request()).expect("足せる");

        assert_eq!(second.region_id, "r2");
        let regions = store.project.expect("書かれている").regions;
        assert_eq!(regions.len(), 2);
        assert_eq!(regions[0].id, "r1");
    }

    #[test]
    fn bbox_はぼかしの分を含み_タイルの数は256四方で数える() {
        let mut store = stored(Vec::new());

        let added = region_add(&mut store, &request()).expect("足せる");

        let bbox = added.preview.bbox;
        assert_eq!(
            (bbox.x, bbox.y, bbox.width, bbox.height),
            (94, 94, 312, 212)
        );
        assert_eq!(added.preview.tiles, 4);
    }

    #[test]
    fn dry_run_は何も書かず_bbox_とタイルの数だけ返す() {
        let store = stored(Vec::new());

        let preview = region_preview(&store, &request()).expect("決められる");

        assert_eq!(preview.tiles, 4);
        assert_eq!(preview.bbox.width, 312);
        assert!(store.calls.is_empty());
        assert_eq!(store.project, Some(project_with(Vec::new())));
    }

    #[test]
    fn 版が違えば競合で何も書かない() {
        let mut store = stored(Vec::new());
        let stale = RegionAdd {
            expected_revision: Some(6),
            ..request()
        };

        let result = region_add(&mut store, &stale);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn dry_run_でも版が違えば競合になる() {
        let store = stored(Vec::new());
        let stale = RegionAdd {
            expected_revision: Some(8),
            ..request()
        };

        assert!(matches!(
            region_preview(&store, &stale),
            Err(Error::Conflict(_))
        ));
    }

    #[test]
    fn 版が合えば足せる() {
        let mut store = stored(Vec::new());
        let current = RegionAdd {
            expected_revision: Some(7),
            ..request()
        };

        assert!(region_add(&mut store, &current).is_ok());
    }

    #[test]
    fn 不正な多角形とぼかしは入力の誤りで何も書かない() {
        let cases = [
            RegionAdd {
                polygon: vec![(1.0, 1.0), (2.0, 2.0)],
                ..request()
            },
            RegionAdd {
                polygon: vec![(1.0, 1.0), (2.0, 2.0), (3.0, 3.0)],
                ..request()
            },
            RegionAdd {
                feather: -1.0,
                ..request()
            },
            RegionAdd {
                feather: f64::NAN,
                ..request()
            },
        ];

        for case in cases {
            let mut store = stored(Vec::new());

            let result = region_add(&mut store, &case);

            assert!(
                matches!(result, Err(Error::InvalidInput(_))),
                "{:?}",
                case.polygon
            );
            assert!(store.calls.is_empty());
        }
    }

    #[test]
    fn 画像の外にある範囲は入力の誤りで何も書かない() {
        let mut store = stored(Vec::new());
        let outside = RegionAdd {
            feather: 0.0,
            polygon: vec![(2000.0, 100.0), (2100.0, 100.0), (2100.0, 200.0)],
            ..request()
        };

        let result = region_add(&mut store, &outside);

        assert!(matches!(result, Err(Error::InvalidInput(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 画像の端にはみ出す範囲は足せる() {
        let mut store = stored(Vec::new());
        let partly = RegionAdd {
            feather: 0.0,
            polygon: vec![(-50.0, 100.0), (50.0, 100.0), (50.0, 200.0)],
            ..request()
        };

        let added = region_add(&mut store, &partly).expect("足せる");

        assert_eq!(added.preview.bbox.x, 0);
        assert_eq!(added.preview.bbox.width, 50);
    }

    #[test]
    fn プロジェクトが無ければ対象なしで何も書かない() {
        let mut store = FakeStore::default();

        let result = region_add(&mut store, &request());

        assert!(matches!(result, Err(Error::NotFound(_))));
        assert!(store.calls.is_empty());
    }
}
