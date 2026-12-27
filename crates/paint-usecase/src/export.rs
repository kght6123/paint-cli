use crate::codec::ImageCodec;
use crate::error::Error;
// export は、読むだけ。保存の約束 Store ではなく、読む約束 ProjectReader を受け取る。
use crate::store::{ImageRef, ProjectReader};
use paint_domain::hash::blake3_hex;
use paint_domain::image::{Image, MAX_BYTES};

// 書き出した結果。png はファイルに書くバイト列で、書くのは paint-cli の側（usecase はファイルに触れない）。
pub struct Exported {
    pub height: u32,
    pub png: Vec<u8>,
    pub width: u32,
}

/// プロジェクトの画像を、PNG のバイト列にする。
/// 順番は、project.json を読む → blob を読む → ハッシュを確かめる → PNG にする。確かめる前の画素は PNG にしない。
/// # Errors
/// プロジェクトか blob が無いとき（3）、blob の中身がハッシュと違うとき（5）、project.json の大きさが不正か上限超えのとき（1）、project.json の大きさと blob が合わないとき（1）。
pub fn export(source: &impl ProjectReader, codec: &impl ImageCodec) -> Result<Exported, Error> {
    let project = source.read_project()?;
    // blob を読む前に、あるべき長さ（幅×高さ×4）を決めて渡す。長さが違うファイルは、読む側が先に断る。
    let expected = expected_len(&project.image)?;
    let pixels = source.read_blob(&project.image.blob, expected)?;
    // 画像は、ハッシュを確かめてから作る。
    let image = verified_image(&project.image, pixels)?;
    let png = codec.encode(&image)?;

    Ok(Exported {
        height: image.height(),
        png,
        width: image.width(),
    })
}

// project.json の幅と高さから、画素列の長さを数える。0 や数えられないほど大きいとき、読み込みの上限（MAX_BYTES）を超えるときは、project.json が壊れているので内部エラー。blob は読まない。
pub(crate) fn expected_len(reference: &ImageRef) -> Result<usize, Error> {
    let len = Image::byte_len(reference.width, reference.height)
        .map_err(|error| Error::Internal(format!("project.json の大きさが不正です: {error:?}")))?;
    // MAX_BYTES は、init が受け付ける画素列の上限と同じ。それより大きい project.json は、この paint が作ったものではない。
    if len > MAX_BYTES {
        return Err(Error::Internal(format!(
            "project.json の大きさが上限を超えています（{len} バイト、上限 {MAX_BYTES} バイト）"
        )));
    }
    Ok(len)
}

// 画素の BLAKE3 が、blob の名前（project.json に書いてあるハッシュ）と同じかを確かめて、同じなら画像にする。
// 違えば HashMismatch（終了コード5）。ファイルが書き換わった、途中で切れた、などをここで見つける。
pub(crate) fn verified_image(reference: &ImageRef, pixels: Vec<u8>) -> Result<Image, Error> {
    let actual = blake3_hex(&pixels);
    if actual != reference.blob {
        return Err(Error::HashMismatch(format!(
            "blob の中身がハッシュと合いません（期待 {}、実際 {actual}）",
            reference.blob
        )));
    }
    // ハッシュが合っているのに大きさが合わないのは、project.json の食い違い。入力の誤りではなく内部の誤り（1）にする。{error:?} は Debug の形で表示する。
    Image::new(reference.width, reference.height, pixels).map_err(|error| {
        Error::Internal(format!(
            "project.json と blob の大きさが合いません: {error:?}"
        ))
    })
}

#[cfg(test)]
mod tests {
    // テストでは、読む約束と PNG の約束を、メモリ上の偽物で満たす。
    use super::export;
    use crate::codec::ImageCodec;
    use crate::error::Error;
    use crate::store::{ImageRef, Project, ProjectReader};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;
    use std::cell::Cell;

    // 中身の無い偽物。encode は、画素の前に幅と高さの下位1バイトを付けただけのバイト列にする（受け取った画像を確かめるため）。
    struct FakeCodec;

    // blob と project.json の読み込み結果を、そのまま返す偽物。成功も失敗も入れられる。
    struct FakeSource {
        // 偽物は、read_blob に渡された長さを覚える（まだ呼ばれていなければ None）。
        asked_len: Cell<Option<usize>>,
        blob: Result<Vec<u8>, Error>,
        project: Result<Project, Error>,
    }

    impl ImageCodec for FakeCodec {
        // export では decode を使わない。使われたら失敗にする（先頭の _ は「使わない引数」の印）。
        fn decode(&self, _bytes: &[u8]) -> Result<Image, Error> {
            Err(Error::Internal("export では使わない".to_string()))
        }

        fn encode(&self, image: &Image) -> Result<Vec<u8>, Error> {
            // to_le_bytes() は、数をバイトの並びにする。[0] は先頭のバイト。
            let mut bytes = vec![
                image.width().to_le_bytes()[0],
                image.height().to_le_bytes()[0],
            ];
            bytes.extend_from_slice(image.pixels());
            Ok(bytes)
        }
    }

    impl ProjectReader for FakeSource {
        fn read_blob(&self, _hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
            self.asked_len.set(Some(expected_len));
            // clone() で、持っている結果を複製して返す。
            self.blob.clone()
        }

        fn read_project(&self) -> Result<Project, Error> {
            self.project.clone()
        }
    }

    // 2×1 画素の画像のプロジェクト。blob の名前は、画素のハッシュ。
    fn project_for(pixels: &[u8]) -> Project {
        Project {
            checkpoints: Vec::new(),
            image: ImageRef {
                blob: blake3_hex(pixels),
                height: 1,
                width: 2,
            },
            last_seq: 1,
            next_region: 1,
            project_revision: 1,
            regions: Vec::new(),
        }
    }

    fn source(project: Project, pixels: &[u8]) -> FakeSource {
        FakeSource {
            asked_len: Cell::new(None),
            blob: Ok(pixels.to_vec()),
            project: Ok(project),
        }
    }

    #[test]
    fn 画素と大きさを画像にしてエンコードに渡す() {
        let pixels = [1, 2, 3, 4, 5, 6, 7, 8];
        let source = source(project_for(&pixels), &pixels);

        let exported = export(&source, &FakeCodec).expect("書き出せる");

        assert_eq!((exported.width, exported.height), (2, 1));
        assert_eq!(exported.png, [2, 1, 1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn blob_の中身がハッシュと違えばハッシュ不一致になる() {
        let pixels = [1, 2, 3, 4, 5, 6, 7, 8];
        // tampered は「書き換えられた」の意味。最後の1バイトだけ違う。
        let tampered = [1, 2, 3, 4, 5, 6, 7, 9];
        let source = source(project_for(&pixels), &tampered);

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::HashMismatch(_))));
    }

    #[test]
    fn blob_が無ければそのエラーを返しエンコードしない() {
        let pixels = [0; 8];
        let source = FakeSource {
            asked_len: Cell::new(None),
            blob: Err(Error::NotFound("blob がありません".to_string())),
            project: Ok(project_for(&pixels)),
        };

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn プロジェクトを読めなければそのエラーを返す() {
        let source = FakeSource {
            asked_len: Cell::new(None),
            blob: Ok(Vec::new()),
            project: Err(Error::NotFound("プロジェクトがありません".to_string())),
        };

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn ハッシュが合っても大きさが合わなければ内部エラーになる() {
        // 4 バイトは 1 画素分。project.json は 2×1 画素（8 バイト）と言っているので、大きさが合わない。
        let pixels = [1, 2, 3, 4];
        let source = source(project_for(&pixels), &pixels);

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    // Cell は、借りたまま（&self）でも中身を書き換えられる入れ物。偽物が、渡された長さを覚えておく。
    fn blob_を読むとき_project_json_の幅かける高さかける4を長さとして渡す() {
        let pixels = [1, 2, 3, 4, 5, 6, 7, 8];
        let source = source(project_for(&pixels), &pixels);

        export(&source, &FakeCodec).expect("書き出せる");

        assert_eq!(source.asked_len.get(), Some(8));
    }

    #[test]
    // 幅 0 の project.json。init では作られないので、壊れているとして断る。
    fn 幅か高さが0の_project_json_はblobを読まずに内部エラーになる() {
        let mut project = project_for(&[0; 8]);
        project.image.width = 0;
        let source = source(project, &[0; 8]);

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::Internal(_))));
        assert_eq!(source.asked_len.get(), None);
    }

    #[test]
    // 16384×8193×4 は、上限（16384×8192×4）より 1 行ぶん大きい。
    fn 上限を超える大きさの_project_json_はblobを読まずに内部エラーになる() {
        let mut project = project_for(&[0; 8]);
        project.image.width = 16384;
        project.image.height = 8193;
        let source = source(project, &[0; 8]);

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::Internal(_))));
        assert_eq!(source.asked_len.get(), None);
    }

    #[test]
    // 上限ちょうどは、断らずに blob を読みに行く（asked_len が入る）。偽の blob は、project.json のハッシュと違う中身（[1; 8]）なので、読んだあとのハッシュで HashMismatch になる。内部エラー（上限超え）にはならない。> を >= にすると、ここで内部エラーになって落ちる。
    fn 上限ちょうどの大きさの_project_json_はblobを読みに行く() {
        let mut project = project_for(&[0; 8]);
        project.image.width = 16384;
        project.image.height = 8192;
        let source = source(project, &[1; 8]);

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::HashMismatch(_))));
        assert_eq!(source.asked_len.get(), Some(536_870_912));
    }

    #[test]
    // u32::MAX 同士の掛け算は数えきれない。blob を読む前に断るので、asked_len は None のまま。
    fn 大きさを数えられない_project_json_はblobを読まずに内部エラーになる() {
        let mut project = project_for(&[0; 8]);
        project.image.width = u32::MAX;
        project.image.height = u32::MAX;
        let source = source(project, &[0; 8]);

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::Internal(_))));
        assert_eq!(source.asked_len.get(), None);
    }
}
