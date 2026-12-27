// このクレートのエラーの型。
use crate::error::Error;
// fill.rs の共通の流れと、結果の型を使い回す。
use crate::fill::{Filled, Target, apply_to_region, image_error, preview_in_project};
// dry-run の結果（bbox とタイルの数）。
use crate::region::RegionPreview;
// NewBlob は、新しく書く blob（名前と画素）。
use crate::record::NewBlob;
// ログの行と、読む・書く約束。ImageRef は、画像 1 枚の参照（blob の名前・幅・高さ）。ログの source にも使う。
use crate::store::{ImageRef, LogLine, ProjectReader, Store};
// blake3_hex は、画素列から blob の名前（BLAKE3 の 16 進）を作る。外部の画像も、init と同じ名前の付け方にする。
use paint_domain::hash::blake3_hex;
// Image は画像の型、MAX_BYTES は、画素列の大きさの上限（誤りのメッセージに入れる）。
use paint_domain::image::{Image, MAX_BYTES};
// check_place は、dry-run も本番と同じ確かめをするために、このクレートでも呼ぶ。
// check_source は、patch self の dry-run も本番と同じ確かめ（コピー元が画像と重なるか）をするために、このクレートでも呼ぶ。as は、名前を付け替える。このファイルの patch_self・patch_external と、名前がぶつからないようにする。
use paint_domain::patch::{
    MAX_EXTERNAL_BYTES, MAX_SHRINK, PatchError, Place, check_patch_external, check_source,
    patch_external as patch_external_image, patch_self as patch_self_image,
};

// patch --from external の頼み方。external は、CLI が読んで復号した外部の画像（借りる。元のファイルのパスは、ここには無い）、place は貼る長方形、region は貼る先の範囲の id。
// <'a> は、external を借りている長さの名前（ライフタイム）。借りた画像が生きている間だけ、この値を使える。
pub struct PatchExternal<'a> {
    pub expected_revision: Option<u64>,
    // &'a Image は、借りた画像。元のファイルのパスは持たない。
    pub external: &'a Image,
    // 貼る長方形。
    pub place: Place,
    pub region: String,
}

// patch --from self の頼み方。region は貼る先の範囲の id、offset は (dx, dy)（コピー元 = コピー先 + offset、整数）、expected_revision は指定されたときだけ、いまの project_revision と合うか確かめる。
pub struct PatchSelf {
    // 指定されたときだけ、いまの版と合うか確かめる。
    pub expected_revision: Option<u64>,
    // (i32, i32) は、符号つきの整数 2 つの組。コピー元 = コピー先 + offset。
    pub offset: (i32, i32),
    // 貼る範囲の id。持ち主のある文字（String）。
    pub region: String,
}

/// 外部の画像を place に拡大・縮小して、範囲の窓に重ねる。保存の順番は、外部の画像の blob → 結果の blob → ログ → project.json（`record` のとおり）。外部の画像は、復号した画素を BLAKE3 の名前で .paint/blobs に写すので、元のファイルが無くなっても、ログから辿れる。
/// # Errors
/// `patch_self` と同じ。place が不正なとき（幅か高さが 0、大きすぎる、画像と重ならない）は、入力の誤り（2）。
pub fn patch_external(
    store: &mut (impl Store + ProjectReader),
    // '_ は、ライフタイムの名前を省く書き方。
    request: &PatchExternal<'_>,
) -> Result<Filled, Error> {
    // 借りた画像（&Image）は Copy なので、そのまま取り出せる。クロージャが使う。
    let external = request.external;
    // Place は Copy。
    let place = request.place;
    // 外部の画像の blob の名前と、ログに残す参照（blob の名前と画素の大きさ）。
    // 名前は、画素の BLAKE3。init で画像を書くときと同じ付け方なので、同じ画素なら、同じ名前の blob になる。
    let hash = blake3_hex(external.pixels());
    // ログに残す参照。blob の名前と画素の大きさがあれば、元のファイルが無くても、--blobs からリプレイできる。
    let source = ImageRef {
        blob: hash.clone(),
        height: external.height(),
        width: external.width(),
    };
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };

    apply_to_region(
        store,
        target,
        // 結果の blob のほかに、外部の画像の blob も書く。
        // Some(...) は、「外部の画像の blob も書く」という値。apply_to_region が、結果の blob の前に書く。
        Some(NewBlob {
            hash: &hash,
            pixels: external.pixels(),
        }),
        // map_err(patch_error) は、domain の PatchError を、このクレートの Error にする。place の誤りは入力の誤り（2）になる。
        |image, mask| patch_external_image(image, mask, external, place).map_err(patch_error),
        // ログの行は、結果の画像・place・範囲・通し番号と、外部の画像の参照（source）を持つ。source は、持ち主ごと移す。
        |image, region, seq| LogLine::PatchExternal {
            image,
            place,
            region,
            seq,
            source,
        },
    )
}

/// 貼ったときの bbox（ぼかしを含む）と触れるタイルの数だけを返す。blob は読まず、何も書かない。版と範囲、place の確かめは、本番と同じ。
/// # Errors
/// `patch_external` と同じ（blob と書き込みの失敗を除く）。
pub fn patch_external_preview(
    source: &impl ProjectReader,
    request: &PatchExternal<'_>,
) -> Result<RegionPreview, Error> {
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };
    // blob は読まない。dry-run は、project.json の大きさだけで、place を確かめる。
    let project = source.read_project()?;
    // 版と範囲を、本番と同じに確かめて、bbox とタイルの数を得る。
    let preview = preview_in_project(&project, target)?;

    // place が画像と重なるか。画像の大きさは、project.json の値を使う（blob は読まない）。
    // 外部の画像の大きさと縮小の倍率も、place と同じ関数で確かめる（本番と同じ判定）。
    check_patch_external(
        request.external,
        request.place,
        project.image.width,
        project.image.height,
    )
    .map_err(patch_error)?;

    Ok(preview)
}

/// 範囲の窓に、画像の中の別の場所の画素を重ねて、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。範囲の外とぼかしの外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob か範囲が無いとき（3）、コピー元（窓を offset だけずらした長方形）が画像と 1 画素も重ならないとき（2）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、project.json が壊れているとき（1）、保存に失敗したとき。
pub fn patch_self(
    store: &mut (impl Store + ProjectReader),
    request: &PatchSelf,
) -> Result<Filled, Error> {
    // (i32, i32) は Copy なので、そのまま取り出せる。クロージャが使う。
    let offset = request.offset;
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };

    apply_to_region(
        store,
        target,
        // 書く blob は、貼った結果の 1 つだけ。
        None,
        // map_err は、Err の中身だけを別の型に変える。domain の PatchError を、このクレートの Error にする。
        |image, mask| patch_self_image(image, mask, offset).map_err(patch_error),
        // ログの行は、パッチの内容（範囲・offset）と、結果の画像・通し番号を持つ。
        |image, region, seq| LogLine::PatchSelf {
            image,
            offset,
            region,
            seq,
        },
    )
}

/// 貼ったときの bbox（ぼかしを含む）と触れるタイルの数だけを返す。blob は読まず、何も書かない。
/// # Errors
/// `patch_self` と同じ（blob と書き込みの失敗を除く）。コピー元が画像とまったく重ならないときも、本番と同じく入力の誤り（2）。
pub fn patch_self_preview(
    source: &impl ProjectReader,
    request: &PatchSelf,
) -> Result<RegionPreview, Error> {
    // blob は読まない。dry-run は、project.json の大きさと範囲の bbox だけで、コピー元を確かめる。
    let project = source.read_project()?;
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };
    // 版と範囲を、本番と同じに確かめて、bbox（ぼかしを含む窓）とタイルの数を得る。
    let preview = preview_in_project(&project, target)?;

    // bbox を offset だけずらした長方形が、画像と重なるか（本番の patch_self と同じ判定）。
    check_source(
        preview.bbox,
        project.image.width,
        project.image.height,
        request.offset,
    )
    // Err なら patch_error で Error にして、? で終える。
    .map_err(patch_error)?;

    // 確かめ終えた。bbox とタイルの数を成功として返す。
    Ok(preview)
}

// place・コピー元の誤りは、頼み方の誤り（入力の誤り、終了コード2）。画像を作れなかった誤りは、内部エラー。
// PatchError の形を、全部書き分ける（_ を使わない）。
fn patch_error(error: PatchError) -> Error {
    match error {
        PatchError::EmptyPlace => {
            Error::InvalidInput("--place の幅と高さは 1 以上にしてください".to_string())
        }
        // inner は、中の値の名前。画像を作れなかったのは、ふつうは起きない内部エラー。
        // 外部の画像が大きすぎる（復号後 64MiB まで）。
        PatchError::ExternalTooLarge => Error::InvalidInput(format!(
            "外部の画像が大きすぎます（復号後の画素列は {MAX_EXTERNAL_BYTES} バイト以下にしてください）"
        )),
        PatchError::Image(inner) => image_error(inner),
        PatchError::OutsidePlace => {
            Error::InvalidInput("--place が画像と重なりません（貼る先が画像の外です）".to_string())
        }
        // コピー元（窓を offset だけずらした長方形）が画像の外なのも、頼み方の誤り（入力の誤り、終了コード 2）。
        PatchError::OutsideSource => Error::InvalidInput(
            "コピー元が画像と重なりません（--offset でずらした先が、画像の外です）".to_string(),
        ),
        PatchError::TooLargePlace => Error::InvalidInput(format!(
            // {MAX_BYTES} は、定数の値を埋める。
            "--place が大きすぎます（幅×高さ×4 は {MAX_BYTES} バイト以下にしてください）"
        )),
        // ViewError は、From で Error に直せる（view と同じ）。
        // 外部の画像を、place の幅（高さ）の 64 倍より大きい倍率で縮めることはできない。
        PatchError::TooMuchShrink => Error::InvalidInput(format!(
            "縮小の倍率が大きすぎます（外部の画像の幅と高さは、--place の幅と高さの {MAX_SHRINK} 倍以下にしてください）"
        )),
        PatchError::View(inner) => Error::from(inner),
    }
}

#[cfg(test)]
mod tests {
    // テストは、ほんもののファイルを使わず、メモリの偽物（FakeStore）に書く。
    use super::{
        PatchExternal, PatchSelf, patch_external, patch_external_preview, patch_self,
        patch_self_preview,
    };
    use crate::error::Error;
    use crate::store::{ImageRef, LogLine, Project, ProjectReader, Region, Store};
    use paint_domain::hash::blake3_hex;
    // テストで、外部の画像を作る。
    use paint_domain::image::Image;
    use paint_domain::patch::Place;
    // Cell は、借りたままでも中の値を書き換えられる箱（読む側は &self なので、数えるのに使う）。
    use std::cell::Cell;

    // const は、決まった値に名前を付ける。
    const WIDTH: u32 = 8;
    const HEIGHT: u32 = 6;
    // 範囲 r1（x 1〜3・y 1〜3 の窓）と同じ位置・同じ大きさの place。
    // const に、構造体も書ける（値は、コンパイルのときに決まる）。
    const PLACE: Place = Place {
        h: 3,
        w: 3,
        x: 1,
        y: 1,
    };

    // 保存の偽物（fill.rs のテストと同じ形）。blob（元の画素）を 1 つ持ち、書かれた blob・行・project と、呼ばれた段の順と、blob を読んだ回数を記録する。
    #[derive(Default)]
    // Store と ProjectReader の偽物。呼ばれた順番と、書かれた中身を覚える。
    struct FakeStore {
        blob: Vec<u8>,
        blob_reads: Cell<u32>,
        // &'static str は、プログラムの間ずっと生きている文字（"blob" のような文字の値）。
        calls: Vec<&'static str>,
        lines: Vec<LogLine>,
        project: Option<Project>,
        put: Vec<(String, Vec<u8>)>,
    }

    // impl 型 for 型 は、約束（trait）を、その型に実装する。
    impl ProjectReader for FakeStore {
        fn read_blob(&self, _hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
            // Cell の get と set で、&self のまま数を 1 足す。
            self.blob_reads.set(self.blob_reads.get() + 1);
            Ok(self.blob.clone())
        }

        fn read_project(&self) -> Result<Project, Error> {
            self.project
                .clone()
                // ok_or_else は、None を Err に変える。
                .ok_or_else(|| Error::NotFound("project.json".to_string()))
        }
    }

    impl Store for FakeStore {
        fn discard_unconfirmed(&mut self, _last_seq: u64) -> Result<(), Error> {
            // push は、後ろに足す。呼ばれた順を覚える。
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
            // to_string / to_vec は、借りたものから持ち主のある複製を作る。
            self.put.push((hash.to_string(), pixels.to_vec()));
            Ok(())
        }

        fn write_project(&mut self, project: &Project) -> Result<(), Error> {
            self.calls.push("project");
            self.project = Some(project.clone());
            Ok(())
        }
    }

    // 元の画素。x に応じて色が変わる、全部不透明な画像（左端から順に 10、20、30…）。
    // 元の画像の画素（x ごとに赤が違う、不透明）。
    fn original() -> Vec<u8> {
        let mut pixels = Vec::new();
        for _ in 0..HEIGHT {
            for x in 0..WIDTH {
                let value = u8::try_from(x * 10 + 10).unwrap_or(0);
                pixels.extend_from_slice(&[value, 0, 0, 255]);
            }
        }
        pixels
    }

    // 範囲 r1（x 1〜3、y 1〜3 の四角、ぼかしなし）を持つプロジェクト。版 3、通し番号 2。
    fn stored() -> FakeStore {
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
                regions: vec![Region {
                    feather: 0.0,
                    id: "r1".to_string(),
                    polygon: vec![(1.0, 1.0), (4.0, 1.0), (4.0, 4.0), (1.0, 4.0)],
                }],
            }),
            blob,
            // .. は、残りのフィールドを、ほかの値（ここでは Default）から取る。
            ..FakeStore::default()
        }
    }

    fn request(region: &str) -> PatchSelf {
        PatchSelf {
            expected_revision: None,
            offset: (3, 0),
            region: region.to_string(),
        }
    }

    #[test]
    fn 貼ると_blob_ログ_project_の順に書き画像は新しい_blob_になる() {
        // 偽物は書き換わるので、mut。
        let mut store = stored();

        let done = patch_self(&mut store, &request("r1")).expect("貼れる");

        // 書く順番は、blob → ログ → project.json（未確定のログの切り捨てが先頭）。
        assert_eq!(store.calls, ["truncate", "blob", "log", "project"]);
        // Option の中身を、持ち主ごと取り出す。
        let project = store.project.expect("書かれている");
        assert_eq!((project.last_seq, project.project_revision), (3, 4));
        assert_eq!(done.project_revision, 4);
        assert_eq!(project.image.blob, done.blob);
        assert_eq!(project.regions.len(), 1);
    }

    #[test]
    fn 新しい_blob_はコピー先だけがコピー元の画素になる() {
        let mut store = stored();

        let done = patch_self(&mut store, &request("r1")).expect("貼れる");

        // first() は先頭の要素（無ければ None）。clone() で複製。(a, b) で、組を 2 つの変数に分ける。
        let (name, pixels) = store.put.first().expect("blob が書かれた").clone();
        assert_eq!(name, blake3_hex(&pixels));
        assert_eq!(name, done.blob);
        // 元の画素列。
        let before = original();
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let at = ((y * WIDTH + x) * 4) as usize;
                let inside = (1..4).contains(&x) && (1..4).contains(&y);
                // コピー先 (x, y) には、コピー元 (x + 3, y) の画素が入る。範囲の外は、元のまま。
                // offset (3, 0) なので、コピー元は 3 画素（12 バイト）うしろ。
                let source = if inside { at + 12 } else { at };
                // スライス同士を比べる。
                assert_eq!(pixels[at..at + 4], before[source..source + 4], "({x}, {y})");
            }
        }
    }

    #[test]
    fn ログの行は範囲の_id_と_offset_と結果の画像と通し番号を持つ() {
        let mut store = stored();

        let done = patch_self(&mut store, &request("r1")).expect("貼れる");

        assert_eq!(
            store.lines,
            [LogLine::PatchSelf {
                image: ImageRef {
                    blob: done.blob,
                    height: HEIGHT,
                    width: WIDTH,
                },
                offset: (3, 0),
                region: "r1".to_string(),
                seq: 3,
            }]
        );
    }

    #[test]
    fn 知らない範囲は対象なしで何も書かない() {
        let mut store = stored();

        let result = patch_self(&mut store, &request("r9"));

        // matches! は、値がその形に合うかを true / false で返す。_ は、中身は問わない。
        assert!(matches!(result, Err(Error::NotFound(_))));
        // 何も書いていない。
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 期待する版が違えば競合で何も書かず_blob_も読まない() {
        let mut store = stored();
        let wrong = PatchSelf {
            // ..request("r1") と合わせて、版だけ違う頼み方を作る。
            expected_revision: Some(9),
            // struct の更新記法。残りは request("r1") と同じ。
            ..request("r1")
        };

        let result = patch_self(&mut store, &wrong);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
        assert_eq!(store.blob_reads.get(), 0);
    }

    #[test]
    fn プレビューは_blob_を読まず何も書かずに_bbox_とタイルの数を返す() {
        let store = stored();

        let preview = patch_self_preview(&store, &request("r1")).expect("返る");

        assert_eq!((preview.bbox.x, preview.bbox.y), (1, 1));
        assert_eq!((preview.bbox.width, preview.bbox.height), (3, 3));
        assert_eq!(preview.tiles, 1);
        assert_eq!(store.blob_reads.get(), 0);
        assert!(store.calls.is_empty());
    }

    #[test]
    fn プレビューも知らない範囲と違う版は断る() {
        let store = stored();
        let wrong = PatchSelf {
            expected_revision: Some(9),
            ..request("r1")
        };

        assert!(matches!(
            patch_self_preview(&store, &request("r2")),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            patch_self_preview(&store, &wrong),
            Err(Error::Conflict(_))
        ));
    }

    #[test]
    fn blob_の中身がハッシュと違えば何も書かない() {
        let mut store = stored();
        // ^= は、ビットを反転して入れ直す（1 ビットだけ壊す）。
        store.blob[0] ^= 1;

        let result = patch_self(&mut store, &request("r1"));

        assert!(matches!(result, Err(Error::HashMismatch(_))));
        assert!(store.calls.is_empty());
    }

    // ここから patch external のテスト。
    // 3×3 の外部の画像。色は位置で決まる（青の値が 10 から 90）。
    // 外部の画像（3×3）を作る部品。
    fn external() -> Image {
        let mut pixels = Vec::new();
        // 9_u8 は、型を u8 と決めた 9。
        for index in 0..9_u8 {
            pixels.extend_from_slice(&[0, 200, 10 * (index + 1), 255]);
        }
        Image::new(3, 3, pixels).expect("作れる")
    }

    // 戻り値の 'a は、external を借りている長さと同じ、という指定。
    fn external_request<'a>(external: &'a Image, region: &str) -> PatchExternal<'a> {
        PatchExternal {
            expected_revision: None,
            external,
            place: PLACE,
            region: region.to_string(),
        }
    }

    #[test]
    fn 外部の画像の_blob_を先に書き_結果の_blob_ログ_project_の順に書く() {
        let mut store = stored();
        let image = external();

        let done = patch_external(&mut store, &external_request(&image, "r1")).expect("貼れる");

        // 書く順番。blob が 2 回続く。
        assert_eq!(store.calls, ["truncate", "blob", "blob", "log", "project"]);
        // 1 つめの blob は外部の画像（名前は画素の BLAKE3）、2 つめは結果。
        // blob は 2 回書かれる。
        assert_eq!(store.put.len(), 2);
        assert_eq!(store.put[0].0, blake3_hex(image.pixels()));
        // put は (名前, 画素) の組の並び。.0 は名前、.1 は画素。
        assert_eq!(store.put[0].1, image.pixels());
        assert_eq!(store.put[1].0, done.blob);
        let project = store.project.expect("書かれている");
        assert_eq!((project.last_seq, project.project_revision), (3, 4));
        assert_eq!(project.image.blob, done.blob);
    }

    #[test]
    fn 結果の画素は範囲の窓だけが外部の画素になる() {
        let mut store = stored();
        let image = external();

        patch_external(&mut store, &external_request(&image, "r1")).expect("貼れる");

        // 2 つめに書かれた blob（結果）の画素を借りる。
        // 結果の blob の画素列（2 つめに書いた方）。
        let pixels = &store.put[1].1;
        let before = original();
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let at = ((y * WIDTH + x) * 4) as usize;
                let inside = (1..4).contains(&x) && (1..4).contains(&y);
                if inside {
                    // 窓の中の位置 (x-1, y-1) の、外部の画像（幅 3）の中のバイトの番号。
                    let source = (((y - 1) * 3 + (x - 1)) * 4) as usize;
                    assert_eq!(
                        pixels[at..at + 4],
                        image.pixels()[source..source + 4],
                        "({x}, {y})"
                    );
                } else {
                    assert_eq!(pixels[at..at + 4], before[at..at + 4], "({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn ログの行は外部の画像の_blob_と大きさと_place_と結果の画像を持つ() {
        let mut store = stored();
        // 幅 4・高さ 2 の外部の画像（幅と高さが違うので、取り違えれば分かる）。
        // vec![9; 32] は、9 を 32 個並べた Vec。4×2×4 バイト。
        let image = Image::new(4, 2, vec![9; 32]).expect("作れる");

        let done = patch_external(&mut store, &external_request(&image, "r1")).expect("貼れる");

        assert_eq!(
            store.lines,
            [LogLine::PatchExternal {
                image: ImageRef {
                    blob: done.blob,
                    height: HEIGHT,
                    width: WIDTH,
                },
                place: PLACE,
                region: "r1".to_string(),
                seq: 3,
                source: ImageRef {
                    blob: blake3_hex(image.pixels()),
                    height: 2,
                    width: 4,
                },
            }]
        );
    }

    #[test]
    fn 知らない範囲と違う版は何も書かず_blob_も読まない() {
        let image = external();

        let mut store = stored();
        // 範囲 r9 は無い。
        let unknown = patch_external(&mut store, &external_request(&image, "r9"));
        assert!(matches!(unknown, Err(Error::NotFound(_))));
        assert!(store.calls.is_empty());

        // 版だけ違う頼み方。
        let wrong = PatchExternal {
            expected_revision: Some(9),
            // 残りは、external_request と同じ値から取る（struct の更新記法）。
            ..external_request(&image, "r1")
        };
        let stale = patch_external(&mut store, &wrong);
        assert!(matches!(stale, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
        assert_eq!(store.blob_reads.get(), 0);
    }

    #[test]
    fn 画像と重ならない_place_は入力の誤りで何も書かない() {
        let image = external();

        // 重ならない・幅 0・大きすぎる、の 4 通り。
        for place in [
            Place {
                h: 3,
                w: 3,
                x: 8,
                y: 0,
            },
            Place {
                h: 3,
                w: 3,
                x: 0,
                y: -3,
            },
            Place {
                h: 0,
                w: 3,
                x: 1,
                y: 1,
            },
            Place {
                h: 8_192,
                w: 16_385,
                x: 1,
                y: 1,
            },
        ] {
            let mut store = stored();
            let request = PatchExternal {
                place,
                ..external_request(&image, "r1")
            };

            let result = patch_external(&mut store, &request);

            // どの place で失敗したかを、メッセージに出す。
            assert!(matches!(result, Err(Error::InvalidInput(_))), "{place:?}");
            assert!(store.calls.is_empty(), "{place:?}");
        }
    }

    #[test]
    fn blob_の中身がハッシュと違えば外部の画像も書かない() {
        let mut store = stored();
        store.blob[0] ^= 1;
        let image = external();

        let result = patch_external(&mut store, &external_request(&image, "r1"));

        assert!(matches!(result, Err(Error::HashMismatch(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 外部のプレビューは_blob_を読まず何も書かずに_bbox_とタイルの数を返す() {
        let store = stored();
        let image = external();

        let preview =
            patch_external_preview(&store, &external_request(&image, "r1")).expect("返る");

        assert_eq!((preview.bbox.x, preview.bbox.y), (1, 1));
        assert_eq!((preview.bbox.width, preview.bbox.height), (3, 3));
        assert_eq!(preview.tiles, 1);
        assert_eq!(store.blob_reads.get(), 0);
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 外部のプレビューも知らない範囲_違う版_重ならない_place_を断る() {
        let store = stored();
        let image = external();
        let stale = PatchExternal {
            expected_revision: Some(9),
            ..external_request(&image, "r1")
        };
        let outside = PatchExternal {
            place: Place {
                h: 3,
                w: 3,
                x: 8,
                y: 0,
            },
            ..external_request(&image, "r1")
        };

        assert!(matches!(
            patch_external_preview(&store, &external_request(&image, "r9")),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            patch_external_preview(&store, &stale),
            Err(Error::Conflict(_))
        ));
        assert!(matches!(
            patch_external_preview(&store, &outside),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn 縮小の倍率か大きさが上限を超える外部の画像は入力の誤りで何も書かない() {
        // place は幅 1・高さ 3。外部の幅が 64 以下なら通り、65 なら断る（縮小の倍率の上限）。
        let narrow = Place {
            h: 3,
            w: 1,
            x: 1,
            y: 1,
        };
        // 幅 64（ちょうど 64 倍）の外部の画像。vec![9; n] は、9 を n 個並べた Vec。
        let ok = Image::new(64, 3, vec![9; 64 * 3 * 4]).expect("作れる");
        // 幅 65（65 倍）。
        let too_wide = Image::new(65, 3, vec![9; 65 * 3 * 4]).expect("作れる");
        // 4097×4096 は、画素列が 64MiB を 1 列だけ超える。
        // 大きさの上限を超える外部の画像。
        let huge = Image::new(4_097, 4_096, vec![0; 4_097 * 4_096 * 4]).expect("作れる");
        // request は、外部の画像と place から、要求を作るクロージャ。..（構造更新）で、残りは external_request と同じ。
        let request = |external, place| PatchExternal {
            place,
            ..external_request(external, "r1")
        };

        let mut store = stored();
        // 上限ちょうどは通る。
        assert!(patch_external(&mut store, &request(&ok, narrow)).is_ok());

        // 断る 2 つの場合を順に試す。
        for (external, place) in [(&too_wide, narrow), (&huge, PLACE)] {
            let mut store = stored();

            // 本番。
            let result = patch_external(&mut store, &request(external, place));
            // dry-run。
            let preview = patch_external_preview(&store, &request(external, place));

            // 本番も入力の誤り（終了コード 2）。matches! は、形が合うかを bool にする。
            assert!(matches!(result, Err(Error::InvalidInput(_))));
            // dry-run も同じ。
            assert!(matches!(preview, Err(Error::InvalidInput(_))));
            assert!(store.calls.is_empty());
        }
        // 上限ちょうどの dry-run は通る。
        assert!(patch_external_preview(&stored(), &request(&ok, narrow)).is_ok());
    }

    #[test]
    fn 外部の_blob_と結果の_blob_が同じ名前でも_2回とも_blob_として書く() {
        // 範囲（x 1〜3・y 1〜3 の窓）の外には何も無い画像（全部同じ画素）に、同じ画素を貼ると、結果の画像は元のまま。外部の画像（画像全体と同じ大きさ）が、結果と同じ画素になる。
        let mut store = stored();
        // repeat は、配列を n 回つなげる。画像全体を同じ 1 色にする。
        store.blob = [7, 8, 9, 255].repeat((WIDTH * HEIGHT) as usize);
        // as_mut は、中身を書き換える形で借りる。project があるときだけ入る。
        if let Some(project) = store.project.as_mut() {
            // project.json の画像の名前も、新しい画素の名前にそろえる。
            project.image.blob = blake3_hex(&store.blob);
        }
        // 外部の画像は、いまの画像と同じ画素。
        let external = Image::new(WIDTH, HEIGHT, store.blob.clone()).expect("作れる");
        let place = Place {
            h: HEIGHT,
            w: WIDTH,
            x: 0,
            y: 0,
        };
        let request = PatchExternal {
            place,
            ..external_request(&external, "r1")
        };

        let done = patch_external(&mut store, &request).expect("貼れる");

        // 外部の blob と結果の blob は、同じ名前（同じ画素）。put_blob は 2 回呼ばれる（書く側が、同じ名前の上書きを受けられる必要がある）。
        assert_eq!(store.put.len(), 2);
        // 2 回とも同じ名前。
        assert_eq!(store.put[0].0, store.put[1].0);
        // 結果の blob の名前とも同じ。
        assert_eq!(store.put[0].0, done.blob);
        assert_eq!(store.calls, ["truncate", "blob", "blob", "log", "project"]);
    }

    #[test]
    fn 巨大な_place_が_1_画素しか重ならなくても窓の分しか作らず軽い() {
        let mut store = stored();
        let external = Image::new(2, 2, [90, 80, 70, 255].repeat(4)).expect("作れる");
        // place は 16384×8192（上限ちょうど、画素列 512MiB）。画像とは (0..2, 0..2) だけが重なり、範囲の窓（x 1〜3・y 1〜3）との重なりは (1, 1) の 1 画素。全体を作れば、512MiB を確保して何十秒もかかる。
        let request = PatchExternal {
            place: Place {
                h: 8_192,
                w: 16_384,
                x: -16_382,
                y: -8_190,
            },
            ..external_request(&external, "r1")
        };
        // 時間を測り始める（Instant は、いまの時刻）。
        let started = std::time::Instant::now();

        let result = patch_external(&mut store, &request);

        assert!(result.is_ok());
        // 3 秒未満で終わる（全体を作ると何十秒もかかる）。
        assert!(started.elapsed().as_secs() < 3, "窓の分しか作っていない");
        // 変わったのは (1, 1) の 1 画素だけ。
        let pixels = &store.put[1].1;
        let before = original();
        // 画素の番号を 0 から順に見て、
        let changed: Vec<usize> = (0..pixels.len() / 4)
            // 元と違う画素だけを残し、
            .filter(|&n| pixels[n * 4..n * 4 + 4] != before[n * 4..n * 4 + 4])
            // 番号の Vec にまとめる。
            .collect();
        // 変わったのは (1, 1) の 1 画素だけ。
        assert_eq!(changed, [(WIDTH + 1) as usize]);
    }

    #[test]
    fn コピー元が画像とまったく重ならなければ入力の誤りで何も書かない() {
        // 窓は x 1〜4・y 1〜4（画像は 8×6）。ずらした先が、画像の右（x 7 で左端が 8）・左（x -4 で右端が 0）・下・上に、ちょうど外れる offset を並べる。
        let outside = [(7, 0), (-4, 0), (0, 5), (0, -4), (100, 100)];

        // offset を 1 つずつ。
        for offset in outside {
            // 範囲 r1 のあるメモリの偽物。
            let mut store = stored();
            // offset だけ違う頼み方（..request("r1") で残りは同じ）。
            let mine = PatchSelf {
                offset,
                ..request("r1")
            };

            // 本番。
            let real = patch_self(&mut store, &mine);
            // dry-run。
            let preview = patch_self_preview(&store, &mine);

            // 本番も dry-run も入力の誤り（終了コード 2）。何も書かない。
            assert!(matches!(real, Err(Error::InvalidInput(_))), "{offset:?}");
            assert!(matches!(preview, Err(Error::InvalidInput(_))), "{offset:?}");
            // 何も書いていない。
            assert!(store.calls.is_empty(), "{offset:?}");
        }
    }

    #[test]
    fn コピー元が一部でも画像に重なれば通る() {
        // 1 画素だけ重なる境目（右は x 6 で左端が 7、左は x -3 で右端が 1）。dry-run も通り、本番は書く。
        for offset in [(6, 0), (-3, 0), (0, 4), (0, -3)] {
            // メモリの偽物。
            let mut store = stored();
            // offset だけ違う頼み方。
            let mine = PatchSelf {
                offset,
                ..request("r1")
            };

            // dry-run は通る。
            let preview = patch_self_preview(&store, &mine);
            // 本番も通る。
            let real = patch_self(&mut store, &mine);

            // dry-run が成功。
            assert!(preview.is_ok(), "{offset:?}");
            // 本番が成功。
            assert!(real.is_ok(), "{offset:?}");
            // 書いた順番は、blob → ログ → project。
            assert_eq!(
                store.calls,
                ["truncate", "blob", "log", "project"],
                "{offset:?}"
            );
        }
    }
}
