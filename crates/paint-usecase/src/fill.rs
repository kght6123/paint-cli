use crate::error::Error;
// pub(crate) の関数。blob の長さを数えることと、ハッシュを確かめて画像にすることは、export・view・pick と同じ部品を使う。
use crate::export::{expected_len, verified_image};
// NewBlob は、新しく書く blob（名前と画素）。record は、blob → ログ → project.json の順に書く部品。
use crate::record::{NewBlob, ensure_expected_revision, record};
// dry-run の結果（bbox とタイルの数）は、region add と同じ型を使う。
use crate::region::RegionPreview;
use crate::store::{ImageRef, LogLine, Project, ProjectReader, Region, Store};
use paint_domain::fill::{Rgba, fill_image};
use paint_domain::hash::blake3_hex;
// Image は画像の型、ImageError は画像を作れなかったときの誤り。
use paint_domain::image::{Image, ImageError};
// Mask は被覆率のマスク。
use paint_domain::region::{Bounds, Mask, region_bounds, region_mask, tile_count};
// once は、値を 1 つだけ返す並び（chain でつなぐ）。
use std::iter::once;

// fill の頼み方。region は塗る範囲の id（r1 など）、color は塗る色、expected_revision は指定されたときだけ、いまの project_revision と合うか確かめる。
// color は Copy の配列。region は、持ち主のある文字（String）で受け取る。
pub struct Fill {
    pub color: Rgba,
    pub expected_revision: Option<u64>,
    pub region: String,
}

// 塗った結果。blob は新しい画像の名前（BLAKE3）、preview は塗る範囲の bbox（ぼかしを含む）と触れるタイルの数、project_revision は塗ったあとの版。
#[derive(Clone, Debug, PartialEq)]
// preview は、塗る範囲の bbox とタイルの数。
pub struct Filled {
    pub blob: String,
    pub preview: RegionPreview,
    pub project_revision: u64,
}

// 範囲に画素を重ねる操作（fill・patch）に共通の頼み方。どの範囲か（id）と、期待する版。
#[derive(Clone, Copy)]
// pub(crate) は、このクレートの中だけに公開。'a はライフタイム（借りた文字が生きている間だけ、この値も使える）。
pub(crate) struct Target<'a> {
    // Option は、あるか無いか。Some(値) か None。
    pub expected_revision: Option<u64>,
    // &'a str は、借りた文字（持ち主は別にいる）。
    pub region: &'a str,
}

/// 範囲を単色で塗って、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。範囲の外とぼかしの外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob か範囲が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、project.json が壊れているとき（1）、保存に失敗したとき。
// 書く約束 Store と、読む約束 ProjectReader の両方を満たす値を、書き換える借り方（&mut）で受け取る。
pub fn fill(store: &mut (impl Store + ProjectReader), request: &Fill) -> Result<Filled, Error> {
    // Rgba は Copy の配列なので、そのまま取り出せる。クロージャが使う。
    let color = request.color;
    // Target は、借りた id と、期待する版をまとめた値。
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };

    // 共通の流れに、「塗り方」と「ログの行の作り方」の 2 つのクロージャを渡す。
    apply_to_region(
        store,
        target,
        // 書く blob は、塗った結果の 1 つだけ。
        None,
        // 画像と範囲のマスクを受け取って、塗った新しい画像を返す関数。
        |image, mask| fill_image(image, mask, color).map_err(image_error),
        // 結果の画像の参照・範囲の id・通し番号を受け取って、ログの行を作る関数。
        |image, region, seq| LogLine::Fill {
            color,
            image,
            region,
            seq,
        },
    )
}

/// 塗ったときの bbox（ぼかしを含む）と触れるタイルの数だけを返す。blob は読まず、何も書かない。
/// # Errors
/// `fill` と同じ（blob と書き込みの失敗を除く）。
// 読む約束だけを受け取るので、何も書けない。
pub fn fill_preview(source: &impl ProjectReader, request: &Fill) -> Result<RegionPreview, Error> {
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };

    // 最後の式（; なし）が、戻り値。
    preview_for_region(source, target)
}

// 範囲に画素を重ねる操作の共通の流れ。project.json を読む → 版と範囲を確かめる → blob を読んでハッシュを確かめる → マスクを作る → paint で新しい画像を作る → 新しい blob・ログ・project.json の順で書く。
// paint は、元の画像と範囲のマスクから、新しい画像を作る関数。make_line は、結果の画像の参照・範囲の id・通し番号から、ログの行を作る関数。
pub(crate) fn apply_to_region(
    // &mut は、書き換える借り方。impl A + B は、2 つの約束を両方満たす型なら何でも受け取る。
    store: &mut (impl Store + ProjectReader),
    // '_ は、ライフタイムの名前を省く書き方。
    target: Target<'_>,
    // 結果の blob のほかに、いっしょに書く blob（patch external の、外部の画像）。無ければ None。結果の blob より先に書く。
    extra: Option<NewBlob<'_>>,
    // FnOnce は、1 回だけ呼ぶ関数の約束。借りた画像とマスクから、新しい画像（か Error）を作る。
    paint: impl FnOnce(&Image, &Mask) -> Result<Image, Error>,
    // 結果の画像の参照・範囲の id・通し番号から、ログの行を作る。
    make_line: impl FnOnce(ImageRef, String, u64) -> LogLine,
) -> Result<Filled, Error> {
    let project = store.read_project()?;
    // 版と範囲を確かめる。ここで失敗すれば、blob も読まず、何も書かない。
    let region = find_region(&project, target)?;
    // 塗る範囲の bbox とタイルの数。保存されている範囲が使えなければ、ここで内部エラー。
    let preview = preview_of(&project, &region)?;
    // blob を読む前に、あるべき長さ（幅×高さ×4）を決める。
    let expected = expected_len(&project.image)?;
    // 長さが違うファイルは、読む側が先に断る。
    let pixels = store.read_blob(&project.image.blob, expected)?;
    // BLAKE3 が名前と合うかを確かめてから画像にする（違えば終了コード5）。
    let image = verified_image(&project.image, pixels)?;
    // 範囲の多角形とぼかしから、被覆率のマスクを作る。
    let mask = region_mask(
        &region.polygon,
        region.feather,
        project.image.width,
        project.image.height,
    )
    // map_err は、Err の中身だけを別の型に変える。{error:?} は、Debug の形の文字。保存されている範囲の誤りは、入力の誤りではなく、project.json が壊れている（内部エラー）。
    .map_err(|error| stored_error(&region, &format!("{error:?}")))?;
    // image と mask は借りるだけ。新しい画像を作る。
    let painted = paint(&image, &mask)?;
    // 新しい blob の名前は、画素の BLAKE3。同じ画素なら、同じ名前になる。
    let hash = blake3_hex(painted.pixels());
    // project.json に書く、新しい画像の参照。
    let reference = ImageRef {
        // clone() は複製。hash は、このあとも借りて使う。
        blob: hash.clone(),
        height: project.image.height,
        width: project.image.width,
    };
    // ログの行に渡す複製。reference は、record に渡して使う。
    let line_image = reference.clone();
    // region は、このあと使わないので、中の id を持ち主ごと取り出す（複製しない）。
    let id = region.id;

    // 書く blob の並び。extra（あれば）→ 結果の順。into_iter は、Option を「0 個か 1 個の並び」にする。chain は、並びをつなぐ。once は、1 つだけの並び。
    let blobs: Vec<NewBlob<'_>> = extra
        // Option の into_iter は、Some なら 1 つ、None なら 0 個の並び。
        .into_iter()
        // chain は、並びのうしろに別の並びをつなぐ。結果の blob は、extra のあと。
        .chain(once(NewBlob {
            hash: &hash,
            pixels: painted.pixels(),
        }))
        // collect は、並びを Vec に集める。型は左の Vec<NewBlob> で決まる。
        .collect();

    // blob → ログ → project.json の順で書く。範囲の一覧は、record が、いまのまま引き継ぐ。
    let next = record(
        store,
        &project,
        // blobs は Vec。& で、スライスとして借りる。
        &blobs,
        reference,
        // 通し番号を受け取って、ログの行を作るクロージャ。通し番号は、record が決める。
        |seq| make_line(line_image, id, seq),
    )?;

    Ok(Filled {
        blob: hash,
        preview,
        project_revision: next.project_revision,
    })
}

// 版と範囲を確かめて、範囲の bbox（ぼかしを含む）とタイルの数を返す。blob は読まず、何も書かない（--dry-run の本体）。
pub(crate) fn preview_for_region(
    // 読む約束だけを満たす型を、借りて受け取る（書けない）。
    source: &impl ProjectReader,
    target: Target<'_>,
) -> Result<RegionPreview, Error> {
    let project = source.read_project()?;

    // project を読んだあとの確かめは、preview_in_project に分けた（patch external が、place も確かめるときに使う）。
    preview_in_project(&project, target)
}

// 読んだ project に対して、版と範囲を確かめ、bbox とタイルの数を返す。patch external は、これのあとで place も確かめる。
pub(crate) fn preview_in_project(
    // 読んだ project を借りる。
    project: &Project,
    target: Target<'_>,
) -> Result<RegionPreview, Error> {
    // dry-run も、本番と同じ確かめ（版と範囲）を通る。
    let region = find_region(project, target)?;

    // 範囲の bbox とタイルの数を返す。最後の式なので戻り値。
    preview_of(project, &region)
}

// stroke・smudge の --region 用。変わりうる四角 reach を、範囲の四角（ぼかしを含む）との重なりにする。範囲が無ければ「対象なし」（終了コード3）。範囲を付けなければ reach のまま。
pub(crate) fn within_region(
    project: &Project,
    region: Option<&str>,
    reach: Option<Bounds>,
) -> Result<Option<Bounds>, Error> {
    let Some(id) = region else {
        return Ok(reach);
    };
    let window = preview_of(project, &lookup(project, id)?)?.bbox;

    Ok(reach.and_then(|bounds| bounds.overlap(window)))
}

// stroke・smudge の --region 用。範囲の濃さ（被覆率×ぼかし）のマスク。範囲が無ければ「対象なし」（終了コード3）。
pub(crate) fn region_density(project: &Project, id: &str) -> Result<Mask, Error> {
    let region = lookup(project, id)?;

    region_mask(
        &region.polygon,
        region.feather,
        project.image.width,
        project.image.height,
    )
    .map_err(|error| stored_error(&region, &format!("{error:?}")))
}

// 画像を作れなかったときの内部エラー（元の画像と同じ大きさなので、ふつうは起きない）。
pub(crate) fn image_error(error: ImageError) -> Error {
    // {error:?} は、Debug の形で埋める。
    Error::Internal(format!("できた画像を作れません: {error:?}"))
}

// 版を確かめてから、範囲を id で探す。版の確かめは実行の文なので、let の並びとは別の関数に分ける。
// dry-run と本番の両方が、同じ確かめを通る。
fn find_region(project: &Project, target: Target<'_>) -> Result<Region, Error> {
    // 指定された版と、いまの版が合わなければ、ここで Err（終了コード 4）。
    ensure_expected_revision(project, target.expected_revision)?;
    // 宣言 → 実行 → 戻り値の順を守るため、探す処理は lookup に分けた。
    lookup(project, target.region)
}

// 範囲を id で探して、複製を返す。無ければ「対象なし」（終了コード3）。
// id は &str（借りた文字）。
fn lookup(project: &Project, id: &str) -> Result<Region, Error> {
    project
        .regions
        .iter()
        // find は、条件に合う最初の要素を Some で返す（無ければ None）。|region| ... は、クロージャ。
        .find(|region| region.id == id)
        // cloned は、Option<&Region> の中身を複製して Option<Region> にする。
        .cloned()
        // ok_or_else は、None のときだけ、関数で Err を作る（対象なし、終了コード3）。
        .ok_or_else(|| Error::NotFound(format!("範囲 {id} がありません")))
}

// 範囲の bbox（ぼかしを含む）とタイルの数。保存されている範囲は、region add が確かめたものなので、ここで不正なら project.json が壊れている（内部エラー）。
// bbox は、ぼかしの半径も含めて、画像の中に切った範囲。
fn preview_of(project: &Project, region: &Region) -> Result<RegionPreview, Error> {
    // 範囲が不正なら Err、画像の中に何も無ければ Ok(None)。
    let bounds = region_bounds(
        &region.polygon,
        region.feather,
        project.image.width,
        project.image.height,
    )
    .map_err(|error| stored_error(region, &format!("{error:?}")))?;
    let Some(bbox) = bounds else {
        return Err(stored_error(region, "画像の外です"));
    };

    Ok(RegionPreview {
        bbox,
        tiles: tile_count(bbox),
    })
}

// 保存されている範囲が使えないときの、内部エラー（終了コード1）。
// reason は、理由の文。
fn stored_error(region: &Region, reason: &str) -> Error {
    Error::Internal(format!(
        "project.json の範囲 {} を使えません: {reason}",
        region.id
    ))
}

#[cfg(test)]
mod tests {
    use super::{Fill, fill, fill_preview};
    use crate::error::Error;
    use crate::store::{ImageRef, LogLine, Project, ProjectReader, Region, Store};
    use paint_domain::hash::blake3_hex;
    use std::cell::Cell;

    const WIDTH: u32 = 8;
    const HEIGHT: u32 = 6;

    // 保存の偽物。blob（元の画素）を 1 つ持ち、書かれた blob・行・project と、呼ばれた段の順と、blob を読んだ回数を記録する。
    #[derive(Default)]
    // #[derive(Default)] は、全部のフィールドが「空」の値を作れるようにする。
    struct FakeStore {
        blob: Vec<u8>,
        // Cell は、借りたままでも中の値を書き換えられる入れ物（&self の read_blob から数えるため）。
        blob_reads: Cell<u32>,
        calls: Vec<&'static str>,
        lines: Vec<LogLine>,
        project: Option<Project>,
        put: Vec<(String, Vec<u8>)>,
    }

    impl ProjectReader for FakeStore {
        fn read_blob(&self, _hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
            // Cell の set と get で、読んだ回数を数える。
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

    // 元の画素。全部、不透明な (50, 60, 70)。
    // [50, 60, 70, 255].repeat(n) は、4 バイトの並びを n 回くり返した Vec。
    fn original() -> Vec<u8> {
        [50, 60, 70, 255].repeat((WIDTH * HEIGHT) as usize)
    }

    // 範囲 r1（x 2〜6、y 1〜4 の四角、ぼかしなし）を持つプロジェクト。版 3、通し番号 2。
    fn stored_with(regions: Vec<Region>) -> FakeStore {
        let blob = original();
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
                regions,
            }),
            blob,
            // 残りのフィールドは、既定（空）の値を引き継ぐ。
            ..FakeStore::default()
        }
    }

    fn r1() -> Region {
        Region {
            feather: 0.0,
            id: "r1".to_string(),
            polygon: vec![(2.0, 1.0), (6.0, 1.0), (6.0, 4.0), (2.0, 4.0)],
        }
    }

    fn red(region: &str) -> Fill {
        Fill {
            color: [255, 0, 0, 255],
            expected_revision: None,
            region: region.to_string(),
        }
    }

    #[test]
    fn 塗ると_blob_ログ_project_の順に書き画像は新しい_blob_になる() {
        let mut store = stored_with(vec![r1()]);

        let filled = fill(&mut store, &red("r1")).expect("塗れる");

        assert_eq!(store.calls, ["truncate", "blob", "log", "project"]);
        let project = store.project.expect("書かれている");
        assert_eq!((project.last_seq, project.project_revision), (3, 4));
        assert_eq!(filled.project_revision, 4);
        assert_eq!(project.image.blob, filled.blob);
        assert_eq!((project.image.width, project.image.height), (WIDTH, HEIGHT));
        assert_eq!(project.regions, vec![r1()]);
    }

    #[test]
    fn 新しい_blob_の名前は画素の_blake3_で中身は範囲の中だけ塗られている() {
        let mut store = stored_with(vec![r1()]);

        let filled = fill(&mut store, &red("r1")).expect("塗れる");

        let (name, pixels) = store.put.first().expect("blob が書かれた").clone();
        assert_eq!(name, blake3_hex(&pixels));
        assert_eq!(name, filled.blob);
        assert_eq!(pixels.len(), original().len());
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let at = ((y * WIDTH + x) * 4) as usize;
                // a..b の contains は、値が範囲の中か（b は含まない）。
                let inside = (2..6).contains(&x) && (1..4).contains(&y);
                let expected: [u8; 4] = if inside {
                    [255, 0, 0, 255]
                } else {
                    [50, 60, 70, 255]
                };
                // [a..b] で取り出した 4 バイトと、配列を比べる。
                assert_eq!(pixels[at..at + 4], expected, "({x}, {y})");
            }
        }
    }

    #[test]
    fn ログの行は範囲の_id_と色と結果の画像と通し番号を持つ() {
        let mut store = stored_with(vec![r1()]);

        let filled = fill(&mut store, &red("r1")).expect("塗れる");

        assert_eq!(
            store.lines,
            [LogLine::Fill {
                color: [255, 0, 0, 255],
                image: ImageRef {
                    blob: filled.blob,
                    height: HEIGHT,
                    width: WIDTH,
                },
                region: "r1".to_string(),
                seq: 3,
            }]
        );
    }

    #[test]
    fn 結果の範囲はぼかしを含む_bbox_とタイルの数() {
        let mut store = stored_with(vec![r1()]);

        let filled = fill(&mut store, &red("r1")).expect("塗れる");

        assert_eq!(
            (
                filled.preview.bbox.x,
                filled.preview.bbox.y,
                filled.preview.bbox.width,
                filled.preview.bbox.height
            ),
            (2, 1, 4, 3)
        );
        assert_eq!(filled.preview.tiles, 1);
    }

    #[test]
    fn 知らない範囲は対象なしで何も書かない() {
        let mut store = stored_with(vec![r1()]);

        let result = fill(&mut store, &red("r9"));

        // matches!(値, 形) は、値がその形かを true / false で返す。_ は、中身は見ないという意味。
        assert!(matches!(result, Err(Error::NotFound(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 期待する版が違えば競合で何も書かず_blob_も読まない() {
        let mut store = stored_with(vec![r1()]);
        let request = Fill {
            expected_revision: Some(9),
            ..red("r1")
        };

        let result = fill(&mut store, &request);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
        assert_eq!(store.blob_reads.get(), 0);
    }

    #[test]
    fn 期待する版が合えば塗れる() {
        let mut store = stored_with(vec![r1()]);
        let request = Fill {
            expected_revision: Some(3),
            ..red("r1")
        };

        let result = fill(&mut store, &request);

        assert!(result.is_ok());
    }

    #[test]
    fn blob_の中身がハッシュと違えば何も書かない() {
        let mut store = stored_with(vec![r1()]);
        // ^= 1 は、最下位のビットを反転する（1 バイトだけ変える）。
        store.blob[0] ^= 1;

        let result = fill(&mut store, &red("r1"));

        assert!(matches!(result, Err(Error::HashMismatch(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 保存されている範囲が壊れていれば内部エラーで何も書かない() {
        let broken = Region {
            polygon: vec![(1.0, 1.0), (2.0, 2.0), (3.0, 3.0)],
            ..r1()
        };
        let mut store = stored_with(vec![broken]);

        let result = fill(&mut store, &red("r1"));

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 保存されている範囲が画像の外なら内部エラーで何も書かない() {
        let outside = Region {
            polygon: vec![(100.0, 100.0), (120.0, 100.0), (120.0, 120.0)],
            ..r1()
        };
        let mut store = stored_with(vec![outside]);

        let result = fill(&mut store, &red("r1"));

        assert!(matches!(result, Err(Error::Internal(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn プロジェクトが無ければ対象なし() {
        let mut store = FakeStore::default();

        let result = fill(&mut store, &red("r1"));

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn プレビューは_blob_を読まず何も書かずに_bbox_とタイルの数を返す() {
        let store = stored_with(vec![r1()]);

        let preview = fill_preview(&store, &red("r1")).expect("返る");

        assert_eq!((preview.bbox.x, preview.bbox.width), (2, 4));
        assert_eq!(preview.tiles, 1);
        assert_eq!(store.blob_reads.get(), 0);
        assert!(store.calls.is_empty());
    }

    #[test]
    fn プレビューも知らない範囲と違う版は断る() {
        let store = stored_with(vec![r1()]);
        let request = Fill {
            expected_revision: Some(9),
            ..red("r1")
        };

        assert!(matches!(
            fill_preview(&store, &red("r2")),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            fill_preview(&store, &request),
            Err(Error::Conflict(_))
        ));
    }
}
