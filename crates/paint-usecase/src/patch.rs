// このクレートのエラーの型。
use crate::error::Error;
// fill.rs の共通の流れと、結果の型を使い回す。
use crate::fill::{Filled, Target, apply_to_region, image_error, preview_in_project};
// dry-run の結果（bbox とタイルの数）。
use crate::region::RegionPreview;
// ログの行と、読む・書く約束。
use crate::store::{LogLine, ProjectReader, Store};
// as は、名前を付け替える。このファイルの patch_self と、名前がぶつからないようにする。
use paint_domain::patch::{PatchError, check_source, patch_self as patch_self_image};

// patch --from self の頼み方。region は貼る先の範囲の id、offset は (dx, dy)（コピー元 = コピー先 + offset、整数）、expected_revision は指定されたときだけ、いまの project_revision と合うか確かめる。
pub struct PatchSelf {
    // 指定されたときだけ、いまの版と合うか確かめる。
    pub expected_revision: Option<u64>,
    // (i32, i32) は、符号つきの整数 2 つの組。コピー元 = コピー先 + offset。
    pub offset: (i32, i32),
    // 貼る範囲の id。持ち主のある文字（String）。
    pub region: String,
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

// domain の誤りを、このクレートの Error にする。コピー元が画像の外なのは頼み方の誤り（入力の誤り、終了コード 2）。画像を作れなかったのは、ふつうは起きない内部エラー。
fn patch_error(error: PatchError) -> Error {
    match error {
        // inner は、中の値の名前。
        PatchError::Image(inner) => image_error(inner),
        // 入力の誤り（終了コード 2）。
        PatchError::OutsideSource => Error::InvalidInput(
            "コピー元が画像と重なりません（--offset でずらした先が、画像の外です）".to_string(),
        ),
    }
}

#[cfg(test)]
mod tests {
    // テストは、ほんもののファイルを使わず、メモリの偽物（FakeStore）に書く。
    use super::{PatchSelf, patch_self, patch_self_preview};
    use crate::error::Error;
    use crate::store::{ImageRef, LogLine, Project, ProjectReader, Region, Store};
    use paint_domain::hash::blake3_hex;
    // Cell は、借りたままでも中の値を書き換えられる箱（読む側は &self なので、数えるのに使う）。
    use std::cell::Cell;

    // const は、決まった値に名前を付ける。
    const WIDTH: u32 = 8;
    const HEIGHT: u32 = 6;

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
                image: ImageRef {
                    blob: blake3_hex(&blob),
                    height: HEIGHT,
                    width: WIDTH,
                },
                last_seq: 2,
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
