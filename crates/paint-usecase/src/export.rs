use crate::codec::ImageCodec;
use crate::error::Error;
use crate::store::{ImageRef, ProjectReader};
use paint_domain::hash::blake3_hex;
use paint_domain::image::Image;

pub struct Exported {
    pub height: u32,
    pub png: Vec<u8>,
    pub width: u32,
}

pub fn export(source: &impl ProjectReader, codec: &impl ImageCodec) -> Result<Exported, Error> {
    let project = source.read_project()?;
    let pixels = source.read_blob(&project.image.blob)?;
    let image = verified_image(&project.image, pixels)?;
    let png = codec.encode(&image)?;

    Ok(Exported {
        height: image.height(),
        png,
        width: image.width(),
    })
}

fn verified_image(reference: &ImageRef, pixels: Vec<u8>) -> Result<Image, Error> {
    let actual = blake3_hex(&pixels);
    if actual != reference.blob {
        return Err(Error::HashMismatch(format!(
            "blob の中身がハッシュと合いません（期待 {}、実際 {actual}）",
            reference.blob
        )));
    }
    Image::new(reference.width, reference.height, pixels).map_err(|error| {
        Error::Internal(format!(
            "project.json と blob の大きさが合いません: {error:?}"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::export;
    use crate::codec::ImageCodec;
    use crate::error::Error;
    use crate::store::{ImageRef, Project, ProjectReader};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;

    struct FakeCodec;

    struct FakeSource {
        blob: Result<Vec<u8>, Error>,
        project: Result<Project, Error>,
    }

    impl ImageCodec for FakeCodec {
        fn decode(&self, _bytes: &[u8]) -> Result<Image, Error> {
            Err(Error::Internal("export では使わない".to_string()))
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
        fn read_blob(&self, _hash: &str) -> Result<Vec<u8>, Error> {
            self.blob.clone()
        }

        fn read_project(&self) -> Result<Project, Error> {
            self.project.clone()
        }
    }

    fn project_for(pixels: &[u8]) -> Project {
        Project {
            image: ImageRef {
                blob: blake3_hex(pixels),
                height: 1,
                width: 2,
            },
            last_seq: 1,
            project_revision: 1,
        }
    }

    fn source(project: Project, pixels: &[u8]) -> FakeSource {
        FakeSource {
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
        let tampered = [1, 2, 3, 4, 5, 6, 7, 9];
        let source = source(project_for(&pixels), &tampered);

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::HashMismatch(_))));
    }

    #[test]
    fn blob_が無ければそのエラーを返しエンコードしない() {
        let pixels = [0; 8];
        let source = FakeSource {
            blob: Err(Error::NotFound("blob がありません".to_string())),
            project: Ok(project_for(&pixels)),
        };

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn プロジェクトを読めなければそのエラーを返す() {
        let source = FakeSource {
            blob: Ok(Vec::new()),
            project: Err(Error::NotFound("プロジェクトがありません".to_string())),
        };

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn ハッシュが合っても大きさが合わなければ内部エラーになる() {
        let pixels = [1, 2, 3, 4];
        let source = source(project_for(&pixels), &pixels);

        let result = export(&source, &FakeCodec);

        assert!(matches!(result, Err(Error::Internal(_))));
    }
}
