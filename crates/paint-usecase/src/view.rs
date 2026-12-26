use crate::codec::ImageCodec;
use crate::error::Error;
use crate::export::{expected_len, verified_image};
use crate::store::ProjectReader;
use paint_domain::view::{Bbox, Sampling, ViewPlan, padded_bbox, plan_view, resample};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewRequest {
    pub bbox: Bbox,
    pub context_pad: u32,
    pub max_side: u32,
    pub sampling: Sampling,
    pub scale: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewInfo {
    pub blob: String,
    pub plan: ViewPlan,
    pub project_revision: u64,
    pub request: ViewRequest,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedView {
    pub id: String,
    pub info: ViewInfo,
}

pub trait ViewSink {
    fn save_view(&self, png: &[u8], info: &ViewInfo) -> Result<String, Error>;
}

pub fn view(
    source: &impl ProjectReader,
    codec: &impl ImageCodec,
    sink: &impl ViewSink,
    request: &ViewRequest,
) -> Result<SavedView, Error> {
    let project = source.read_project()?;
    let reference = &project.image;
    let padded = padded_bbox(
        request.bbox,
        request.context_pad,
        reference.width,
        reference.height,
    )?;
    let plan = plan_view(padded, request.scale, request.max_side)?;
    let expected = expected_len(reference)?;
    let pixels = source.read_blob(&reference.blob, expected)?;
    let image = verified_image(reference, pixels)?;
    let cropped = resample(&image, &plan, request.sampling)?;
    let png = codec.encode(&cropped)?;
    let info = ViewInfo {
        blob: reference.blob.clone(),
        plan,
        project_revision: project.project_revision,
        request: *request,
    };
    let id = sink.save_view(&png, &info)?;

    Ok(SavedView { id, info })
}

#[cfg(test)]
mod tests {
    use super::{ViewInfo, ViewRequest, ViewSink, view};
    use crate::codec::ImageCodec;
    use crate::error::Error;
    use crate::store::{ImageRef, Project, ProjectReader};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;
    use paint_domain::view::{Bbox, Sampling};
    use std::cell::{Cell, RefCell};

    struct FakeCodec;

    struct FakeSource {
        asked_len: Cell<Option<usize>>,
        blob: Vec<u8>,
        project: Result<Project, Error>,
    }

    struct FakeSink {
        fail: Option<Error>,
        saved: RefCell<Vec<(Vec<u8>, ViewInfo)>>,
    }

    impl ImageCodec for FakeCodec {
        fn decode(&self, _bytes: &[u8]) -> Result<Image, Error> {
            Err(Error::Internal("view では使わない".to_string()))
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
        fn read_blob(&self, _hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
            self.asked_len.set(Some(expected_len));
            Ok(self.blob.clone())
        }

        fn read_project(&self) -> Result<Project, Error> {
            self.project.clone()
        }
    }

    impl ViewSink for FakeSink {
        fn save_view(&self, png: &[u8], info: &ViewInfo) -> Result<String, Error> {
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            self.saved.borrow_mut().push((png.to_vec(), info.clone()));
            Ok("vp-0001".to_string())
        }
    }

    fn pixels() -> Vec<u8> {
        (0..8_u8).flat_map(|i| [i * 10, 0, 0, 255]).collect()
    }

    fn source() -> FakeSource {
        let pixels = pixels();
        FakeSource {
            asked_len: Cell::new(None),
            project: Ok(Project {
                image: ImageRef {
                    blob: blake3_hex(&pixels),
                    height: 2,
                    width: 4,
                },
                last_seq: 3,
                project_revision: 7,
            }),
            blob: pixels,
        }
    }

    fn sink() -> FakeSink {
        FakeSink {
            fail: None,
            saved: RefCell::new(Vec::new()),
        }
    }

    fn request() -> ViewRequest {
        ViewRequest {
            bbox: Bbox {
                h: 2,
                w: 4,
                x: 0,
                y: 0,
            },
            context_pad: 0,
            max_side: 1092,
            sampling: Sampling::Nearest,
            scale: 1.0,
        }
    }

    #[test]
    fn 切り出して拡大した画像をエンコードして記録に渡す() {
        let sink = sink();
        let request = ViewRequest {
            bbox: Bbox {
                h: 1,
                w: 2,
                x: 1,
                y: 1,
            },
            scale: 2.0,
            ..request()
        };

        let saved = view(&source(), &FakeCodec, &sink, &request).expect("できる");

        let (png, _) = &sink.saved.borrow()[0];
        let red: Vec<u8> = png[2..].chunks(4).map(|pixel| pixel[0]).collect();
        assert_eq!(&png[..2], [4, 2]);
        assert_eq!(red, [50, 50, 60, 60, 50, 50, 60, 60]);
        assert_eq!(saved.id, "vp-0001");
    }

    #[test]
    fn 記録には画像の版と余白込みの範囲と実際の倍率が入る() {
        let sink = sink();
        let request = ViewRequest {
            bbox: Bbox {
                h: 1,
                w: 2,
                x: 1,
                y: 0,
            },
            context_pad: 1,
            scale: 2.0,
            ..request()
        };

        let saved = view(&source(), &FakeCodec, &sink, &request).expect("できる");

        assert_eq!(
            saved.info.plan.src,
            Bbox {
                h: 2,
                w: 4,
                x: 0,
                y: 0
            }
        );
        assert_eq!((saved.info.plan.out_w, saved.info.plan.out_h), (8, 4));
        assert!((saved.info.plan.scale_x - 2.0).abs() < 1e-12);
        assert_eq!(saved.info.project_revision, 7);
        assert_eq!(saved.info.blob, source().project.expect("ある").image.blob);
        assert_eq!(saved.info.request, request);
        assert_eq!(sink.saved.borrow()[0].1, saved.info);
    }

    #[test]
    fn blob_を読むときは_project_json_の幅かける高さかける4を長さとして渡す() {
        let source = source();

        view(&source, &FakeCodec, &sink(), &request()).expect("できる");

        assert_eq!(source.asked_len.get(), Some(32));
    }

    #[test]
    fn 範囲の誤りはblobを読まず記録もせず入力の誤りになる() {
        let outside = ViewRequest {
            bbox: Bbox {
                h: 1,
                w: 1,
                x: 4,
                y: 0,
            },
            ..request()
        };
        let empty = ViewRequest {
            bbox: Bbox {
                h: 0,
                w: 1,
                x: 0,
                y: 0,
            },
            ..request()
        };

        for bad in [outside, empty] {
            let source = source();
            let sink = sink();

            let result = view(&source, &FakeCodec, &sink, &bad);

            assert!(matches!(result, Err(Error::InvalidInput(_))));
            assert_eq!(source.asked_len.get(), None);
            assert!(sink.saved.borrow().is_empty());
        }
    }

    #[test]
    fn 倍率と上限の誤りはblobを読まず記録もせず入力の誤りになる() {
        let zero_scale = ViewRequest {
            scale: 0.0,
            ..request()
        };
        let zero_side = ViewRequest {
            max_side: 0,
            ..request()
        };

        for bad in [zero_scale, zero_side] {
            let source = source();
            let sink = sink();

            let result = view(&source, &FakeCodec, &sink, &bad);

            assert!(matches!(result, Err(Error::InvalidInput(_))));
            assert_eq!(source.asked_len.get(), None);
            assert!(sink.saved.borrow().is_empty());
        }
    }

    #[test]
    fn blob_の中身がハッシュと違えば記録せずハッシュ不一致になる() {
        let mut source = source();
        source.blob[0] ^= 1;
        let sink = sink();

        let result = view(&source, &FakeCodec, &sink, &request());

        assert!(matches!(result, Err(Error::HashMismatch(_))));
        assert!(sink.saved.borrow().is_empty());
    }

    #[test]
    fn プロジェクトが無ければ対象なしになる() {
        let mut source = source();
        source.project = Err(Error::NotFound("プロジェクトがありません".to_string()));

        let result = view(&source, &FakeCodec, &sink(), &request());

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn 記録に失敗すればそのエラーを返す() {
        let sink = FakeSink {
            fail: Some(Error::Internal("書けません".to_string())),
            saved: RefCell::new(Vec::new()),
        };

        let result = view(&source(), &FakeCodec, &sink, &request());

        assert_eq!(result, Err(Error::Internal("書けません".to_string())));
    }
}
