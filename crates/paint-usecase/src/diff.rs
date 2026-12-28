// diff は diff コマンドのユースケース。2 つのチェックポイントを比べて、構造の差（画素・範囲）と、見比べる 4 枚の画像を記録する。読むだけで、project.json・log.ndjson・blobs は書き換えない（project_revision は上がらない）。
// use は他のファイルの名前を使えるようにする（checkpoint.rs などで説明済み）。ここで使う rollback::find は、チェックポイントを id で探す（無ければ終了コード3）。
// browse::CURRENT は、「いまの状態」を表す名前 "current" の定数（browse.rs で説明済み）。ここでは、比べる側に current を選べるかどうかの判定に使う。
use crate::browse::CURRENT;
use crate::codec::ImageCodec;
use crate::error::Error;
use crate::export::{expected_len, verified_image};
use crate::rollback::find;
use crate::store::{ImageRef, Project, ProjectReader, Region};
use paint_domain::diff::{DiffImages, compare};
use paint_domain::image::Image;
use paint_domain::region::{Bounds, tile_count};

// diff の頼み方。from が比べる前、to が比べたあとのチェックポイントの id（cp-0001 など）。同じ id でもよい（差は 0）。
pub struct DiffRequest {
    pub from: String,
    pub to: String,
}

// (補足) Compared は、diff と paint serve の両方が使う、比べた結果。
// 比べた結果と、見比べる 4 枚の画像。記録（保存）はしていない。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Compared {
    pub info: DiffInfo,
    pub pngs: DiffPngs,
}

// 範囲（region）の違い。id ごとに、足された・消えた・中身（多角形かぼかし）が変わったものの id を、project.json の並び順で持つ。
// Default は、既定値（空の並び 3 つ）を作れるようにする derive。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RegionChanges {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
}

// 比べた片側のチェックポイントの情報。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffSide {
    pub blob: String,
    pub height: u32,
    pub id: String,
    pub project_revision: u64,
    pub width: u32,
}

// 比べた結果。画像以外の全部。project_revision は、いまのプロジェクトの版（diff は上げない）。tiles は、変わった範囲（bbox）に触れるタイルの数。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffInfo {
    pub bbox: Option<Bounds>,
    pub canvas_height: u32,
    pub canvas_width: u32,
    pub changed_pixels: u64,
    pub from: DiffSide,
    pub max_channel_diff: [u8; 4],
    pub project_revision: u64,
    pub regions: RegionChanges,
    pub tiles: u64,
    pub to: DiffSide,
}

// 見比べる 4 枚の画像（PNG のバイト列）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffPngs {
    pub absdiff: Vec<u8>,
    pub after: Vec<u8>,
    pub before: Vec<u8>,
    pub bbox: Vec<u8>,
}

// 記録した結果。dir は、画像を置いたフォルダ（.paint/diffs/ の中、プロジェクトからの相対パス）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SavedDiff {
    pub dir: String,
    pub info: DiffInfo,
}

// 比べる片側の元（チェックポイントか現在）から、比べるのに要る値だけを取り出したもの。
// struct は、いくつかの値をまとめる型。Picked は、持ち主のある値（String・Vec）だけを持つので、借り先（project）が先に無くなっても使える。
struct Picked {
    id: String,
    image: ImageRef,
    project_revision: u64,
    regions: Vec<Region>,
}

// 比べた画像の記録の約束。実装（paint-infra）は、.paint/diffs/ にだけ書く。
// trait は「できること」の約束。ここでは、記録する側が持つべき関数（save_diff）を決める。実装は paint-infra にあり、usecase は中身を知らない。
pub trait DiffSink {
    /// 4 枚の画像を保存して、置いたフォルダ（プロジェクトからの相対パス）を返す。
    /// # Errors
    /// 保存できなかったとき。
    fn save_diff(&self, pngs: &DiffPngs, info: &DiffInfo) -> Result<String, Error>;
}

/// 2 つのチェックポイントを比べる。読む約束（`ProjectReader`）と記録の約束（`DiffSink`）だけを受け取るので、プロジェクトは書き換えられない。
/// 大きさが違うときは、大きいほうの台紙に左上を合わせ、画像の外は透明として比べる（`paint_domain::diff`）。
/// # Errors
/// プロジェクトか、チェックポイントか、その blob が無いとき（3）、blob の中身がハッシュと違うとき（5）、台紙が大きすぎるとき（2）、project.json が壊れているとき・保存に失敗したとき（1）。
pub fn diff(
    source: &impl ProjectReader,
    codec: &impl ImageCodec,
    sink: &impl DiffSink,
    request: &DiffRequest,
) -> Result<SavedDiff, Error> {
    // &impl ProjectReader は「読む約束を満たす値を借りる」。書く約束（Store）は受け取らないので、project.json などは書き換えられない。
    // compare_checkpoints の結果を受けてから、保存（実行）する。実行のあとに let を置かない決まりのため、結果は先に全部そろえてある。
    // 記録する diff は、チェックポイントどうしだけを受け付ける（current は断る）。
    let compared = compare_sides(source, codec, request, false)?;
    let dir = sink.save_diff(&compared.pngs, &compared.info)?;

    Ok(SavedDiff {
        dir,
        info: compared.info,
    })
}

/// 2 つのチェックポイントを比べて、結果と 4 枚の画像を返す。何も書かない（記録の約束も受け取らない）。`paint serve` の読み取り API も、これを使う。
/// 比べる側には、チェックポイントの id のほかに `current`（project.json が今指している現在の絵。版と範囲も現在のもの）も使える。
/// # Errors
/// `diff` の、保存に失敗したとき以外と同じ。
// diff の前半（読む・比べる・画像にする）だけを取り出した関数。diff は、current を断る同じ関数を呼んでから、記録の約束で保存する。記録の約束を受け取らないので、何も書けない。
pub fn compare_checkpoints(
    source: &impl ProjectReader,
    codec: &impl ImageCodec,
    request: &DiffRequest,
) -> Result<Compared, Error> {
    compare_sides(source, codec, request, true)
}

// 比べる本体。allow_current が false なら、current も「チェックポイントが無い」として断る（paint diff の動きを変えないため）。
// bool は、真か偽の 2 択の型。引数 allow_current で、current を許すかを呼ぶ側が決める。
fn compare_sides(
    source: &impl ProjectReader,
    codec: &impl ImageCodec,
    request: &DiffRequest,
    allow_current: bool,
) -> Result<Compared, Error> {
    let project = source.read_project()?;
    // 2 つとも、blob を読む前に探す。無ければ、何も読まずに断る。
    // &project は借りる（読むだけ）。pick の失敗（対象なし）は ? でそのまま返す。
    let from = pick(&project, &request.from, allow_current)?;
    let to = pick(&project, &request.to, allow_current)?;
    let before = load(source, &from.image)?;
    let after = load(source, &to.image)?;
    // compare の失敗（ImageError）は、From の約束で Error に変わる（? が自動で使う）。
    let compared = compare(&before, &after)?;
    let pngs = encode(codec, &compared.images)?;
    let info = DiffInfo {
        bbox: compared.bbox,
        canvas_height: compared.canvas_height,
        canvas_width: compared.canvas_width,
        changed_pixels: compared.changed_pixels,
        from: side(&from.id, from.project_revision, &from.image),
        max_channel_diff: compared.max_channel_diff,
        project_revision: project.project_revision,
        regions: region_changes(&from.regions, &to.regions),
        // Option の map_or(既定値, 関数)。bbox が None なら 0、Some ならタイルの数。
        tiles: compared.bbox.map_or(0, tile_count),
        to: side(&to.id, to.project_revision, &to.image),
    };

    // info と pngs は、同じ名前の変数なので名前だけで書ける（省略）。
    Ok(Compared { info, pngs })
}

// id から比べる側を選ぶ。allow_current で current なら、いまの絵・版・範囲（project.json の今の値）。それ以外は、チェックポイントを id で探す（無ければ対象なし）。
fn pick(project: &Project, id: &str, allow_current: bool) -> Result<Picked, Error> {
    // && は「かつ」。両方が真のときだけ中に入る。入ったら、Ok(...) を早めに return する（Ok は Result の成功の形）。
    if allow_current && id == CURRENT {
        return Ok(Picked {
            id: CURRENT.to_string(),
            // clone() は複製。project は借りているだけなので、持ち主のある値にするには複製が要る。
            image: project.image.clone(),
            project_revision: project.project_revision,
            regions: project.regions.clone(),
        });
    }
    // find は、チェックポイントを id で探して複製を返す（rollback.rs）。複製の持ち主は checkpoint なので、項目をそのまま Picked に移せる（複製し直さない）。
    let checkpoint = find(project, id)?;

    Ok(Picked {
        id: checkpoint.id,
        image: checkpoint.image,
        project_revision: checkpoint.project_revision,
        regions: checkpoint.regions,
    })
}

// blob を読んで、ハッシュを確かめてから画像にする。
fn load(source: &impl ProjectReader, reference: &ImageRef) -> Result<Image, Error> {
    let expected = expected_len(reference)?;
    let pixels = source.read_blob(&reference.blob, expected)?;

    verified_image(reference, pixels)
}

// 4 枚の画像を PNG にする。
fn encode(codec: &impl ImageCodec, images: &DiffImages) -> Result<DiffPngs, Error> {
    Ok(DiffPngs {
        absdiff: codec.encode(&images.absdiff)?,
        after: codec.encode(&images.after)?,
        before: codec.encode(&images.before)?,
        bbox: codec.encode(&images.bbox)?,
    })
}

// チェックポイントの片側の情報。
fn side(id: &str, project_revision: u64, image: &ImageRef) -> DiffSide {
    DiffSide {
        blob: image.blob.clone(),
        height: image.height,
        id: id.to_string(),
        project_revision,
        width: image.width,
    }
}

// 範囲の違い。id が同じで、中身（多角形かぼかし）が違うものは changed。
fn region_changes(from: &[Region], to: &[Region]) -> RegionChanges {
    // クロージャ（その場で書く無名関数）。並びの中から、id が同じ範囲を探して複製する。added・changed・removed の 3 か所で使い回す。
    let find_in = |list: &[Region], id: &str| list.iter().find(|region| region.id == id).cloned();

    RegionChanges {
        added: to
            .iter()
            .filter(|region| find_in(from, &region.id).is_none())
            // filter は条件に合うものだけ残す。map は id の文字を複製して取り出す。collect は Vec にまとめる。
            .map(|region| region.id.clone())
            .collect(),
        changed: to
            .iter()
            // is_some_and は、Some のときだけ条件を調べ、None なら false。old != **region は、中身（多角形とぼかし）の比べ。** は、借りた借りの外し。
            .filter(|region| find_in(from, &region.id).is_some_and(|old| old != **region))
            .map(|region| region.id.clone())
            .collect(),
        removed: from
            .iter()
            .filter(|region| find_in(to, &region.id).is_none())
            .map(|region| region.id.clone())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::{DiffInfo, DiffPngs, DiffRequest, DiffSink, compare_checkpoints, diff};
    use crate::codec::ImageCodec;
    use crate::error::Error;
    use crate::store::{Checkpoint, ImageRef, Project, ProjectReader, Region};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    // 画像の偽物の符号化。幅・高さ・画素をそのまま並べるだけ。
    struct FakeCodec;

    // 読む側の偽物。blob は名前から画素を引く表で持つ。
    struct FakeSource {
        blobs: BTreeMap<String, Vec<u8>>,
        project: Project,
    }

    // 記録の偽物。呼ばれた回数分の（PNG の組, 情報）を持つ。
    struct FakeSink {
        fail: bool,
        saved: RefCell<Vec<(DiffPngs, DiffInfo)>>,
    }

    impl ImageCodec for FakeCodec {
        fn decode(&self, _bytes: &[u8]) -> Result<Image, Error> {
            Err(Error::Internal("diff では使わない".to_string()))
        }

        fn encode(&self, image: &Image) -> Result<Vec<u8>, Error> {
            let mut bytes = vec![
                image.width().to_le_bytes()[0],
                image.height().to_le_bytes()[0],
            ];
            bytes.extend_from_slice(image.pixels());
            Ok(bytes)
        }
    }

    impl ProjectReader for FakeSource {
        fn read_blob(&self, hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
            self.blobs
                .get(hash)
                .cloned()
                .ok_or_else(|| Error::NotFound("blob".to_string()))
        }

        fn read_project(&self) -> Result<Project, Error> {
            Ok(self.project.clone())
        }
    }

    impl DiffSink for FakeSink {
        fn save_diff(&self, pngs: &DiffPngs, info: &DiffInfo) -> Result<String, Error> {
            if self.fail {
                return Err(Error::Internal("保存できません".to_string()));
            }
            self.saved.borrow_mut().push((pngs.clone(), info.clone()));
            Ok(format!(".paint/diffs/{}_{}", info.from.id, info.to.id))
        }
    }

    fn pixels(red: u8, count: usize) -> Vec<u8> {
        (0..count).flat_map(|_| [red, 0, 0, 255]).collect()
    }

    fn reference(pixels: &[u8], width: u32, height: u32) -> ImageRef {
        ImageRef {
            blob: blake3_hex(pixels),
            height,
            width,
        }
    }

    fn region(id: &str, feather: f64) -> Region {
        Region {
            feather,
            id: id.to_string(),
            polygon: vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)],
        }
    }

    fn checkpoint(id: &str, image: ImageRef, regions: Vec<Region>, revision: u64) -> Checkpoint {
        Checkpoint {
            id: id.to_string(),
            image,
            name: None,
            project_revision: revision,
            regions,
            restored_from: None,
            seq: revision,
        }
    }

    // cp-0001 は 2×1 の赤 10（範囲 r1, r2）、cp-0002 は 2×1 の赤 90（範囲 r1 のぼかし変更、r3 追加）、cp-0003 は 3×2 の赤 10。
    fn source() -> FakeSource {
        let small = pixels(10, 2);
        let strong = pixels(90, 2);
        let large = pixels(10, 6);
        let mut blobs = BTreeMap::new();
        for bytes in [&small, &strong, &large] {
            blobs.insert(blake3_hex(bytes), bytes.clone());
        }
        let checkpoints = vec![
            checkpoint(
                "cp-0001",
                reference(&small, 2, 1),
                vec![region("r1", 0.0), region("r2", 0.0)],
                3,
            ),
            checkpoint(
                "cp-0002",
                reference(&strong, 2, 1),
                vec![region("r1", 2.0), region("r3", 0.0)],
                5,
            ),
            checkpoint("cp-0003", reference(&large, 3, 2), Vec::new(), 7),
        ];

        FakeSource {
            blobs,
            project: Project {
                checkpoints,
                image: reference(&strong, 2, 1),
                last_seq: 9,
                next_region: 4,
                project_revision: 9,
                regions: Vec::new(),
            },
        }
    }

    fn sink() -> FakeSink {
        FakeSink {
            fail: false,
            saved: RefCell::new(Vec::new()),
        }
    }

    fn request(from: &str, to: &str) -> DiffRequest {
        DiffRequest {
            from: from.to_string(),
            to: to.to_string(),
        }
    }

    #[test]
    // unwrap() は、失敗なら止まる（テストの中だけ許す）。
    fn 比べるだけの関数は_記録せずに結果と画像を返す() {
        let compared =
            compare_checkpoints(&source(), &FakeCodec, &request("cp-0001", "cp-0002")).unwrap();

        assert_eq!(compared.info.changed_pixels, 2);
        assert_eq!(compared.info.from.id, "cp-0001");
        assert!(!compared.pngs.before.is_empty() && !compared.pngs.after.is_empty());
    }

    #[test]
    // vec![...] は並び（Vec）を作るマクロ。pngs.after[2..] は、偽の符号化の先頭 2 バイト（幅と高さ）を除いた画素。
    fn 現在とチェックポイントを比べると_現在の絵と版と範囲で比べる() {
        let compared =
            compare_checkpoints(&source(), &FakeCodec, &request("cp-0001", "current")).unwrap();

        assert_eq!(compared.info.changed_pixels, 2);
        assert_eq!(compared.info.from.id, "cp-0001");
        assert_eq!(compared.info.to.id, "current");
        assert_eq!(compared.info.to.project_revision, 9);
        assert_eq!(compared.info.to.blob, source().project.image.blob);
        assert_eq!(compared.info.project_revision, 9);
        assert_eq!(
            compared.info.regions.removed,
            vec!["r1".to_string(), "r2".to_string()]
        );
        assert_eq!(compared.pngs.after[2..], pixels(90, 2));
    }

    #[test]
    fn 現在が前の側でも_現在どうしでも比べられる() {
        let reversed =
            compare_checkpoints(&source(), &FakeCodec, &request("current", "cp-0001")).unwrap();
        let same =
            compare_checkpoints(&source(), &FakeCodec, &request("current", "current")).unwrap();

        assert_eq!(reversed.info.from.id, "current");
        assert_eq!(reversed.info.to.id, "cp-0001");
        assert_eq!(reversed.info.changed_pixels, 2);
        assert_eq!(same.info.changed_pixels, 0);
        assert_eq!(same.info.bbox, None);
    }

    #[test]
    // let mut は、あとで書き換える変数。changed.project.image = ... のように、項目に新しい値を入れて、現在の絵が変わったことにする。
    fn 絵が変わると_現在との比較も新しい版と画素で返す() {
        let mut changed = source();
        let blue = pixels(200, 2);
        changed.blobs.insert(blake3_hex(&blue), blue.clone());
        changed.project.image = reference(&blue, 2, 1);
        changed.project.project_revision = 10;

        let compared =
            compare_checkpoints(&changed, &FakeCodec, &request("cp-0002", "current")).unwrap();

        assert_eq!(compared.info.to.project_revision, 10);
        assert_eq!(compared.info.to.blob, blake3_hex(&blue));
        assert_eq!(compared.info.max_channel_diff, [110, 0, 0, 0]);
    }

    #[test]
    // for (from, to) in [...] は、組の配列を 1 つずつ取り出す。matches!(値, 形) は、値がその形かを真偽で返すマクロ。
    fn 記録する_diff_は_現在を受け付けず_何も保存しない() {
        for (from, to) in [("current", "cp-0001"), ("cp-0001", "current")] {
            let sink = sink();

            let result = diff(&source(), &FakeCodec, &sink, &request(from, to));

            assert!(matches!(result, Err(Error::NotFound(_))));
            assert!(sink.saved.borrow().is_empty());
        }
    }

    #[test]
    fn 比べるだけの関数も_無いチェックポイントは対象なしにする() {
        let result = compare_checkpoints(&source(), &FakeCodec, &request("cp-0001", "cp-9999"));

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn 画素の違いと範囲の違いと両側の情報を返し_4枚の画像を記録する() {
        let sink = sink();

        let saved = diff(&source(), &FakeCodec, &sink, &request("cp-0001", "cp-0002")).unwrap();

        assert_eq!(saved.dir, ".paint/diffs/cp-0001_cp-0002");
        assert_eq!(saved.info.changed_pixels, 2);
        assert_eq!(saved.info.max_channel_diff, [80, 0, 0, 0]);
        assert_eq!(saved.info.tiles, 1);
        assert_eq!((saved.info.canvas_width, saved.info.canvas_height), (2, 1));
        assert_eq!(saved.info.regions.added, vec!["r3".to_string()]);
        assert_eq!(saved.info.regions.removed, vec!["r2".to_string()]);
        assert_eq!(saved.info.regions.changed, vec!["r1".to_string()]);
        assert_eq!(saved.info.from.id, "cp-0001");
        assert_eq!(saved.info.from.project_revision, 3);
        assert_eq!(saved.info.to.project_revision, 5);
        assert_eq!(saved.info.project_revision, 9);
        let calls = sink.saved.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, saved.info);
        assert!(!calls[0].0.before.is_empty() && !calls[0].0.bbox.is_empty());
    }

    #[test]
    fn 同じチェックポイントどうしなら差は無い() {
        let saved = diff(
            &source(),
            &FakeCodec,
            &sink(),
            &request("cp-0002", "cp-0002"),
        )
        .unwrap();

        assert_eq!(saved.info.changed_pixels, 0);
        assert_eq!(saved.info.bbox, None);
        assert_eq!(saved.info.tiles, 0);
        assert_eq!(saved.info.regions.changed, Vec::<String>::new());
    }

    #[test]
    fn 大きさが違えば台紙は大きいほうで_大きさの違いも情報に出る() {
        let saved = diff(
            &source(),
            &FakeCodec,
            &sink(),
            &request("cp-0001", "cp-0003"),
        )
        .unwrap();

        assert_eq!((saved.info.canvas_width, saved.info.canvas_height), (3, 2));
        assert_eq!((saved.info.from.width, saved.info.to.width), (2, 3));
        assert_eq!(saved.info.changed_pixels, 4);
    }

    #[test]
    fn 無いチェックポイントは対象なしで_何も保存しない() {
        for (from, to) in [("cp-0009", "cp-0001"), ("cp-0001", "cp-0009")] {
            let sink = sink();

            let result = diff(&source(), &FakeCodec, &sink, &request(from, to));

            assert!(matches!(result, Err(Error::NotFound(_))));
            assert!(sink.saved.borrow().is_empty());
        }
    }

    #[test]
    fn blob_が無ければ対象なし_壊れていればハッシュ不一致() {
        let mut missing = source();
        missing.blobs.clear();
        let mut broken = source();
        for bytes in broken.blobs.values_mut() {
            bytes[0] ^= 1;
        }

        let missing_result = diff(
            &missing,
            &FakeCodec,
            &sink(),
            &request("cp-0001", "cp-0002"),
        );
        let broken_result = diff(&broken, &FakeCodec, &sink(), &request("cp-0001", "cp-0002"));

        assert!(matches!(missing_result, Err(Error::NotFound(_))));
        assert!(matches!(broken_result, Err(Error::HashMismatch(_))));
    }

    #[test]
    fn 保存に失敗すればそのエラーを返す() {
        let sink = FakeSink {
            fail: true,
            saved: RefCell::new(Vec::new()),
        };

        let result = diff(&source(), &FakeCodec, &sink, &request("cp-0001", "cp-0002"));

        assert!(matches!(result, Err(Error::Internal(_))));
    }
}
