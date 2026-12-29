// crate:: は、このクレートの一番上から数えた場所。
use crate::error::Error;
// 保存の順番（blob → ログ → project.json）と、版の確かめは、record.rs の部品を使う。
use crate::record::{ensure_expected_revision, record_with};
use crate::store::{LogLine, Project, ProjectReader, Region, Store};
// closed_curve_points は、点を順に全部通る閉じた曲線を、折れ線の点にする関数（paint-domain の curve.rs）。
use paint_domain::curve::closed_curve_points;
use paint_domain::region::{Bounds, Point, region_bounds, tile_count};

// region add の頼み方。polygon は閉じた多角形の頂点（画像の座標）、feather はぼかしの σ（画素）、expected_revision は指定されたときだけ、いまの project_revision と合うか確かめる。
// フィールドは名前順に並べる（clippy の決まり）。Vec<Point> は、借りずに持ち主ごと受け取る。
// smooth が true なら、polygon の点を順に全部通る閉じた曲線を割った多角形を、範囲として保存する（false なら polygon そのまま）。
pub struct RegionAdd {
    pub expected_revision: Option<u64>,
    pub feather: f64,
    pub polygon: Vec<Point>,
    // bool は true か false。pub は外のファイルからも読める。
    pub smooth: bool,
}

// region add の結果。bbox はぼかしの分も含む、マスクが値を持ちうる範囲。tiles はその範囲が触れるタイルの数。
#[derive(Clone, Copy, Debug, PartialEq)]
// #[derive(Clone, Copy)] は、代入や関数の引数で、値がそのまま複製される（移動しない）ようにする。Bounds と u64 だけなので Copy にできる。
pub struct RegionPreview {
    pub bbox: Bounds,
    pub tiles: u64,
}

// 実際に足したときの結果。region_id は足した範囲の id、project_revision は足したあとの版。
#[derive(Clone, Debug, PartialEq)]
// 足したあとの結果。preview は dry-run と同じ形で、中に bbox とタイルの数を持つ。
pub struct RegionAdded {
    pub preview: RegionPreview,
    pub project_revision: u64,
    pub region_id: String,
}

/// 範囲を足す。保存の順番は `record_with` のとおり（画像は変わらないので blob は書かない）。project_revision と last_seq は上がる。
/// # Errors
/// プロジェクトが無いとき（3）、`expected_revision` が違うとき（4）、多角形か feather が不正・画像の外・大きすぎるとき（2）、保存に失敗したとき。
pub fn region_add(
    // impl A + B は、「A と B の両方を満たす型」なら何でも受け取る。&mut は書き換える借り方。
    store: &mut (impl Store + ProjectReader),
    request: &RegionAdd,
) -> Result<RegionAdded, Error> {
    // いまの project.json を読む。無ければ、対象なし（終了コード3）で抜ける。
    let project = store.read_project()?;
    // 書く前に、版・多角形・ぼかし・範囲を全部確かめる。ここで失敗すれば、何も書かない。polygon は、保存する多角形（なめらかにしたあと）。
    // plan は、組（Vec<Point>, RegionPreview）を返す。let (a, b) = は、組を 2 つの変数に分ける。
    let (polygon, preview) = plan(&project, request)?;
    // 次に振る番号。増える一方の数を project.json が持っているので、rollback で範囲の一覧が戻っても、消えた範囲の id は二度と使わない。足すとあふれるなら、内部エラー（終了コード1）。
    // checked_add は、あふれたら None を返す足し算。ok_or_else は、None のときだけ Err を作る。
    let following = project
        .next_region
        .checked_add(1)
        .ok_or_else(|| Error::Internal("範囲の番号があふれました".to_string()))?;
    // 新しい範囲。id は r の後ろに、いまの番号を付ける。
    let region = Region {
        feather: request.feather,
        id: region_id(project.next_region),
        // 名前だけ書く省略（polygon: polygon と同じ）。上で分けた polygon を、持ち主ごと入れる。
        polygon,
    };
    // 結果に入れる id と、ログの行に渡す複製。クロージャが、それぞれ持ち去って使う。
    let id = region.id.clone();
    let line = region.clone();

    // blob → ログ → project.json の順で書く。画像は変わらないので、blob は空（&[]）。範囲を末尾に足し、次の番号を進める編集を渡す。
    let next = record_with(
        store,
        &project,
        // &[] は、空のスライス（書く blob は無い）。
        &[],
        // |next| ... は、操作のあとの project を受け取って書き換えるクロージャ。push は、並びの末尾に足す。
        |next| {
            next.regions.push(region);
            next.next_region = following;
        },
        // |seq| ... は、通し番号を受け取って、ログの行を作るクロージャ。通し番号は record が決める。
        |seq| LogLine::RegionAdd { region: line, seq },
    )?;

    // preview は、足す前に確かめたときの値。版は、書き終えた project から取る。
    Ok(RegionAdded {
        preview,
        project_revision: next.project_revision,
        region_id: id,
    })
}

/// 範囲を足したときの bbox（ぼかしの分を含む）と、触れるタイルの数だけを返す。何も書かない。
/// # Errors
/// `region_add` と同じ（書き込みの失敗を除く）。
pub fn region_preview(
    // 読む約束だけを受け取る。書く約束（Store）は受け取らないので、何も書けない。
    source: &impl ProjectReader,
    request: &RegionAdd,
) -> Result<RegionPreview, Error> {
    // 読むだけ。
    let project = source.read_project()?;

    // 最後の式が、戻り値。保存する多角形は使わず、preview だけ返す。
    // map は、Ok のときだけ中身を変える（Option の map と同じ考え）。|(_, preview)| は、組を分けて、最初を捨て（_）、preview だけ返すクロージャ。
    plan(&project, request).map(|(_, preview)| preview)
}

// 範囲の id の形（r の後ろに番号）。apply が、指定された id と比べるのにも使う。
pub(crate) fn region_id(number: u64) -> String {
    format!("r{number}")
}

// 版を確かめてから、保存する多角形と、bbox・タイルの数を出す。版の確かめは、実行の文なので、let の並びとは別の関数に分ける。
// dry-run と本番の両方が、同じ確かめを通る。
// 戻り値の型 (Vec<Point>, RegionPreview) は、2 つの値の組（タプル）。Ok の中に入る。
fn plan(project: &Project, request: &RegionAdd) -> Result<(Vec<Point>, RegionPreview), Error> {
    ensure_expected_revision(project, request.expected_revision)?;
    // 宣言 → 実行 → 戻り値の順を守るため、let の並びは shaped に分けた。
    // 最後の式。? は付けず、Result をそのまま返す。
    shaped(project, request)
}

// 保存する多角形を決めてから、その bbox とタイルの数を出す。
// 引数と戻り値の型は plan と同じ。
fn shaped(project: &Project, request: &RegionAdd) -> Result<(Vec<Point>, RegionPreview), Error> {
    // outline は Result<Vec<Point>, Error>。? で、Err ならここで抜ける。
    let polygon = outline(request)?;
    // 右の preview(...) は、同じ名前の関数の呼び出し（変数 preview は、この行の後で使える）。&polygon は借りる。feather は f64 なので、そのまま渡せる。
    let preview = preview(project, &polygon, request.feather)?;

    // Ok((a, b)) は、組を Ok に入れる。外側の ( ) が Ok、内側の ( ) が組。polygon を持ち主ごと返す（上の & の借りは終わっている）。
    Ok((polygon, preview))
}

// 保存する多角形。smooth なら、点を順に全部通る閉じた曲線を割った点（曲線の誤りは入力の誤り）。そうでなければ、頼まれた点のまま。
fn outline(request: &RegionAdd) -> Result<Vec<Point>, Error> {
    // smooth は bool。true のときだけ中に入る。
    if request.smooth {
        // return は、関数をここで抜ける。map_err は、Err の中身だけを変える。Error::from は、曲線の誤り（CurveError）を Error にする関数（From の約束。関数の名前をそのまま渡す）。
        return closed_curve_points(&request.polygon).map_err(Error::from);
    }

    // smooth でなければ、頼まれた点の複製を返す。借りた request から持ち主ごと返すには、複製（clone）が要る。
    Ok(request.polygon.clone())
}

// 多角形と feather を確かめて、bbox（ぼかしを含む）とタイルの数を出す。
// bbox は、ぼかしの半径も含めて、画像の中に切った範囲。
// &[Point] は、Point の並びを借りた型（スライス）。&Vec<Point> も渡せる。
fn preview(project: &Project, polygon: &[Point], feather: f64) -> Result<RegionPreview, Error> {
    // region_bounds は、多角形と feather が不正なら Err、画像の中に何も無ければ Ok(None)。
    // polygon はもう借りた並びなので、& は付けない。
    let bounds = region_bounds(polygon, feather, project.image.width, project.image.height)?;
    // let ... else は、形が合うときだけ変数を作り、合わなければ else の中で抜ける。
    let Some(bbox) = bounds else {
        return Err(Error::InvalidInput(
            "範囲が画像の外です（多角形が、ぼかしの分を含めても画像に届きません）".to_string(),
        ));
    };

    Ok(RegionPreview {
        bbox,
        // 触れるタイルの数（256 四方）。bbox は Copy なので、このあとも使える。
        tiles: tile_count(bbox),
    })
}

#[cfg(test)]
mod tests {
    use super::{RegionAdd, region_add, region_preview};
    use crate::error::Error;
    use crate::store::{ImageRef, LogLine, Project, ProjectReader, Region, Store};
    // テストでも使うので、ここでも取り込む（mod tests の中では、親の use は見えない）。
    use paint_domain::curve::closed_curve_points;

    // 保存の偽物。呼ばれた段の記録と、書かれた行と project を持つ（record.rs のテストと同じ形）。
    #[derive(Default)]
    // #[derive(Default)] は、全部のフィールドが「空」の値を作れるようにする（Default::default()）。
    struct FakeStore {
        // &'static str は、プログラムの最後まで生きる文字（文字列リテラル）の借り。呼ばれた段の名前を並べる。
        calls: Vec<&'static str>,
        lines: Vec<LogLine>,
        project: Option<Project>,
    }

    // trait（約束）を、偽物の型に実装する。
    impl ProjectReader for FakeStore {
        // 先頭が _ の引数は、使わない印。
        fn read_blob(&self, _hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
            Err(Error::NotFound("blob".to_string()))
        }

        fn read_project(&self) -> Result<Project, Error> {
            // Option<Project> を clone() で複製し、ok_or_else で、None を「対象なし」の Err にする。
            self.project
                .clone()
                .ok_or_else(|| Error::NotFound("project.json".to_string()))
        }
    }

    // 書く側の約束。呼ばれた順を calls に積んで、あとで確かめる。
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

    // 幅 1000・高さ 600 の画像のプロジェクト（版 7、通し番号 4）。画素は読まないので、blob は偽でよい。
    fn project_with(regions: Vec<Region>) -> Project {
        Project {
            checkpoints: Vec::new(),
            image: ImageRef {
                blob: "image".to_string(),
                height: 600,
                width: 1000,
            },
            last_seq: 4,
            next_region: 1,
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
            // 今までのテストは、smooth しない。
            smooth: false,
        }
    }

    // なめらかな輪にする頼み。4 つの点（画像の中）を順に通る。
    fn smooth_request() -> RegionAdd {
        RegionAdd {
            feather: 0.0,
            polygon: vec![
                (100.0, 100.0),
                (400.0, 150.0),
                (350.0, 400.0),
                (150.0, 350.0),
            ],
            smooth: true,
            // 残りの項目は、request() の値から引き継ぐ。
            ..request()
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
    // 番号は、project.json が持つ「次の番号」から振る。いまある範囲の最大に 1 を足すのではない（戻して範囲が減っても、使った番号を使い回さないため）。
    fn id_は_project_の次の番号を使い_使うと1進む() {
        // r1 だけが残っているが、次の番号は 9（r2〜r8 は、戻して消えた範囲が使った番号）。
        let mut store = stored(vec![region("r1")]);
        store.project.as_mut().expect("ある").next_region = 9;

        let added = region_add(&mut store, &request()).expect("足せる");

        assert_eq!(added.region_id, "r9");
        let project = store.project.expect("書かれている");
        assert_eq!(project.next_region, 10);
        assert_eq!(project.regions.len(), 2);
    }

    #[test]
    fn 次の番号があふれるなら内部エラーで何も書かない() {
        let mut store = stored(Vec::new());
        store.project.as_mut().expect("ある").next_region = u64::MAX;

        let result = region_add(&mut store, &request());

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(store.calls.is_empty());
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
        // 多角形は x が 100〜400、y が 100〜300。σ = 2（半径 6）で 94〜406 と 94〜306。タイルは 256 四方なので、横は 0 番と 1 番、縦も 0 番と 1 番に触れる。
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
    fn smooth_を付けなければ頼んだ点がそのまま保存される() {
        // stored は、範囲の一覧を渡して、保存の偽物を作る補助。Vec::new() は空の並び（範囲なし）。
        let mut store = stored(Vec::new());

        // &mut は書き換える借り方。expect は Err なら panic。戻り値は使わない。
        region_add(&mut store, &request()).expect("足せる");

        // request() は smooth が false。保存した点は、頼んだ 4 点のまま。
        assert_eq!(
            // store.project は Option<Project>。expect で取り出し、regions[0] は最初の範囲。
            store.project.expect("書かれている").regions[0].polygon,
            request().polygon
        );
    }

    #[test]
    fn smooth_を付けると曲線を割った点が保存され_書いた点を全部通る() {
        let mut store = stored(Vec::new());
        // asked は、頼みの値。あとで、保存した点と比べる。
        let asked = smooth_request();

        region_add(&mut store, &asked).expect("足せる");

        // 取り出した Project の最初の範囲の polygon を、複製して持つ（次の 2 行）。
        let saved = store.project.expect("書かれている").regions[0]
            .polygon
            .clone();
        // 曲線を割った点は、元の 4 点より多く、元の点を全部含む。
        assert!(saved.len() > asked.polygon.len());
        // &asked.polygon は、並びを借りて 1 つずつ見る。point は &(f64, f64)。
        for point in &asked.polygon {
            // contains は、並びにその要素があるか（== で比べる）。{point:?} は、デバッグの形で値を埋める。
            assert!(saved.contains(point), "{point:?}");
        }
        // 閉じた輪の点の列は、最初の点を最後に繰り返さない。
        // first と last は、最初と最後の要素（Option<&T>）。assert_ne! は、等しくないことを確かめる。
        assert_ne!(saved.first(), saved.last());
        // 保存する点は、closed_curve_points の結果そのもの。
        // Ok(saved) と、関数の戻り値（Result）を比べる。saved は持ち主ごと Ok に入れる（これが最後の使い道）。
        assert_eq!(Ok(saved), closed_curve_points(&asked.polygon));
    }

    #[test]
    fn smooth_のログの行は曲線を割った後の点を持ち_smooth_は書かない() {
        let mut store = stored(Vec::new());

        region_add(&mut store, &smooth_request()).expect("足せる");

        // LogLine::RegionAdd は region と seq だけを持つ（smooth の項目が無い）。region の polygon が、割った後の点。
        // regions は、範囲の Vec。
        let saved = store.project.expect("書かれている").regions;
        assert_eq!(
            store.lines,
            // [ ... ] は 1 つだけの配列。LogLine::RegionAdd { ... } は、enum の形の値。store.lines（Vec）と配列を、中身で比べる。
            [LogLine::RegionAdd {
                // 最初の範囲の複製。
                region: saved[0].clone(),
                // ログの通し番号。
                seq: 5
            }]
        );
        // 割った後の点の数は、元の 4 点より多い。
        assert!(saved[0].polygon.len() > 4);
    }

    #[test]
    fn smooth_の_dry_run_は割った後の点で_bbox_を出し何も書かない() {
        // store は読むだけ（mut なし）。written は書く（mut）。
        let store = stored(Vec::new());
        let mut written = stored(Vec::new());

        // region_preview は読むだけ。&smooth_request() は、一時の値を借りる。
        let preview = region_preview(&store, &smooth_request()).expect("決められる");
        let added = region_add(&mut written, &smooth_request()).expect("足せる");

        // dry-run の preview と、書いた結果の preview が同じ。
        assert_eq!(preview, added.preview);
        // calls は、呼ばれた段の記録。空なら、何も書いていない。
        assert!(store.calls.is_empty());
        // project は変わらず、範囲なしのまま。Some(...) は Option に入れた値。
        assert_eq!(store.project, Some(project_with(Vec::new())));
    }

    #[test]
    fn smooth_の誤りは入力の誤りで何も書かない() {
        // 点の名前を短くして、下の並びで使う。(f64, f64) の組が 1 点。
        let a = (100.0, 100.0);
        let b = (400.0, 150.0);
        let c = (350.0, 400.0);
        // (0..1001) は 0 から 1000 までの範囲。map で 1 つずつ点にし、collect で Vec にする。collect の行き先は、左の型（Vec<(f64, f64)>）で決まる。
        let many: Vec<(f64, f64)> = (0..1001)
            // f64::from は、整数を小数に直す。i % 7 は、7 で割った余り。
            .map(|i| (f64::from(i), f64::from(i % 7)))
            .collect();
        // どの要素も Vec<(f64, f64)> なので、1 つの配列にできる。
        let cases = [
            // 3 点未満。
            vec![a, b],
            // 続けて同じ点。
            vec![a, b, b, c],
            // 最後が最初と同じ点（輪を閉じる書き方）。続けて同じ点として断る。
            vec![a, b, c, a],
            // 点が多すぎる（1,000 個まで）。
            many,
            // 全部が一直線（面積 0）。
            vec![a, (200.0, 200.0), (300.0, 300.0)],
        ];

        // Vec を、持ち主ごと 1 つずつ取り出す。
        for polygon in cases {
            let mut store = stored(Vec::new());
            // RegionAdd { polygon, ..smooth_request() } は、polygon だけ変えて、残りは smooth_request() から引き継ぐ。polygon は名前だけの省略。
            let asked = RegionAdd {
                polygon,
                ..smooth_request()
            };

            // expect しないので、Result のまま受ける。
            let result = region_add(&mut store, &asked);

            assert!(
                // Err の中が InvalidInput（引数エラー）の形か。
                matches!(result, Err(Error::InvalidInput(_))),
                // {:?} は、後ろの引数をデバッグの形で埋める。asked.polygon は、失敗した入力の点。
                "{:?}",
                asked.polygon
            );
            // 何も書いていない（calls は、呼ばれた段の記録）。
            assert!(store.calls.is_empty());
        }
    }

    #[test]
    fn プロジェクトが無ければ対象なしで何も書かない() {
        let mut store = FakeStore::default();

        let result = region_add(&mut store, &request());

        assert!(matches!(result, Err(Error::NotFound(_))));
        assert!(store.calls.is_empty());
    }
}
