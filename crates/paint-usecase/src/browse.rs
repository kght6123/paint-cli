// browse は、閲覧用の読み取りのユースケース（paint serve が使う）。読む約束（ProjectReader）と PNG の約束だけを受け取るので、何も書けない。
use crate::codec::ImageCodec;
use crate::error::Error;
// Exported は、export の結果の型（PNG のバイト列と大きさ）。expected_len と verified_image は、export と diff も使う確かめの関数（同じクレートの中だけに見せる pub(crate)）。
use crate::export::{Exported, expected_len, export, verified_image};
use crate::rollback::find;
use crate::store::ProjectReader;

// 「いまの状態」を表す名前。これ以外の名前は、チェックポイントの id（cp-0001 など）として探す。
// pub const は、外にも見せる定数。
pub const CURRENT: &str = "current";

/// いまの状態か、チェックポイントの絵を、PNG にする。順番は、project.json を読む → blob を読む → ハッシュを確かめる → PNG にする。
/// # Errors
/// プロジェクトか、チェックポイントか、blob が無いとき（3）、blob の中身がハッシュと違うとき（5）、project.json が壊れているとき（1）。
// which は、current か、チェックポイントの id。
pub fn snapshot_png(
    source: &impl ProjectReader,
    codec: &impl ImageCodec,
    which: &str,
) -> Result<Exported, Error> {
    // current ならいまの画像で、export と同じ道を通す（早めに return）。
    if which == CURRENT {
        return export(source, codec);
    }
    let project = source.read_project()?;
    // find は、チェックポイントを id で探す（rollback.rs）。無ければ NotFound（404 になる）。
    let checkpoint = find(&project, which)?;
    let expected = expected_len(&checkpoint.image)?;
    let pixels = source.read_blob(&checkpoint.image.blob, expected)?;
    let image = verified_image(&checkpoint.image, pixels)?;
    let png = codec.encode(&image)?;

    // 同じ Exported を作って返す。height: image.height() のように、フィールドの名前と値を書く。
    Ok(Exported {
        height: image.height(),
        png,
        width: image.width(),
    })
}

#[cfg(test)]
mod tests {
    use super::{CURRENT, snapshot_png};
    use crate::codec::ImageCodec;
    use crate::error::Error;
    use crate::store::{Checkpoint, ImageRef, Project, ProjectReader};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;
    use std::collections::BTreeMap;

    // 偽物の PNG: 幅と高さの下位 1 バイトのあとに、画素を並べただけ。
    struct FakeCodec;

    // メモリ上の保存。blob は名前から画素を引く表。
    struct FakeSource {
        blobs: BTreeMap<String, Vec<u8>>,
        project: Project,
    }

    impl ImageCodec for FakeCodec {
        fn decode(&self, _bytes: &[u8]) -> Result<Image, Error> {
            Err(Error::Internal("使わない".to_string()))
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

    fn reference(pixels: &[u8]) -> ImageRef {
        ImageRef {
            blob: blake3_hex(pixels),
            height: 1,
            width: 2,
        }
    }

    // cp-0001 は赤の 2×1、いまの画像は緑の 2×1。
    fn source() -> FakeSource {
        let red = [255, 0, 0, 255, 255, 0, 0, 255];
        let green = [0, 255, 0, 255, 0, 255, 0, 255];
        let mut blobs = BTreeMap::new();
        blobs.insert(blake3_hex(&red), red.to_vec());
        blobs.insert(blake3_hex(&green), green.to_vec());

        FakeSource {
            blobs,
            project: Project {
                checkpoints: vec![Checkpoint {
                    id: "cp-0001".to_string(),
                    image: reference(&red),
                    name: None,
                    project_revision: 2,
                    regions: Vec::new(),
                    restored_from: None,
                    seq: 2,
                }],
                image: reference(&green),
                last_seq: 3,
                next_region: 1,
                project_revision: 3,
                regions: Vec::new(),
            },
        }
    }

    #[test]
    // 偽物のコーデックの encode は、先頭に幅と高さの下位 1 バイトを付ける。png[2..] は、その後ろ（画素）だけ見る。
    fn current_はいまの画像を_cp_の_id_はその時点の画像を_png_にする() {
        let source = source();

        let current = snapshot_png(&source, &FakeCodec, CURRENT).unwrap();
        let first = snapshot_png(&source, &FakeCodec, "cp-0001").unwrap();

        assert_eq!(current.png[2..], [0, 255, 0, 255, 0, 255, 0, 255]);
        assert_eq!(first.png[2..], [255, 0, 0, 255, 255, 0, 0, 255]);
        assert_eq!((first.width, first.height), (2, 1));
    }

    #[test]
    fn 無いチェックポイントは対象なしで_blob_を読まない() {
        let result = snapshot_png(&source(), &FakeCodec, "cp-0099");

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    // values_mut() は、値を書き換える形で順に借りる。bytes[0] ^= 1 は、最初のバイトのビットを 1 つ反転する（^ は排他的論理和）。ハッシュが合わなくなる。
    fn blob_の中身がハッシュと違えばハッシュ不一致() {
        let mut source = source();
        for bytes in source.blobs.values_mut() {
            bytes[0] ^= 1;
        }

        let result = snapshot_png(&source, &FakeCodec, "cp-0001");

        assert!(matches!(result, Err(Error::HashMismatch(_))));
    }
}
