use crate::codec::ImageCodec;
use crate::error::Error;
use crate::export::{expected_len, verified_image};
use crate::store::ProjectReader;
use paint_domain::view::{Bbox, Sampling, ViewPlan, padded_bbox, plan_view, resample};

// view の頼み方。bbox は切り出したい範囲、context_pad はその周りに足す余白、scale は倍率、max_side は出力の長い辺の上限、sampling は拡大・縮小のやり方。
// f64 を持つので Eq は付けられない（NaN どうしは等しくないため）。PartialEq だけ付ける。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewRequest {
    pub bbox: Bbox,
    pub context_pad: u32,
    pub max_side: u32,
    pub sampling: Sampling,
    pub scale: f64,
}

// 記録する内容。どの画像（blob とその時の project_revision）を、どう頼まれて（request）、どう計算したか（plan。余白込みの範囲・出力の大きさ・実際の倍率）。
#[derive(Clone, Debug, PartialEq)]
pub struct ViewInfo {
    pub blob: String,
    pub plan: ViewPlan,
    pub project_revision: u64,
    pub request: ViewRequest,
}

// 記録した結果。id は vp-0001 のような viewport_id。
#[derive(Clone, Debug, PartialEq)]
pub struct SavedView {
    pub id: String,
    pub info: ViewInfo,
}

// view の記録の約束。中身は paint-infra が実装する。&self は、プロジェクト（project.json とログ）を書き換えないという意味。
pub trait ViewSink {
    /// 画像（PNG のバイト列）と記録（JSON）を .paint/views/ に書き、新しい viewport_id を返す。
    /// 書いている途中で失敗したら、書きかけを残さない。
    /// # Errors
    /// 書けないとき。
    fn save_view(&self, png: &[u8], info: &ViewInfo) -> Result<String, Error>;
}

/// 画像の一部を切り出して拡大・縮小し、記録する。project.json とログは変えない（project_revision は上がらない）。
/// 順番は、project.json を読む → 範囲と倍率を決める → blob を読む → ハッシュを確かめる → 変換 → PNG → 記録。頼み方の誤りは、blob を読む前に断る。
/// # Errors
/// プロジェクトか blob が無いとき（3）、blob の中身がハッシュと違うとき（5）、bbox や倍率や上限の誤り（2）、project.json と blob が合わないとき（1）、記録できないとき。
pub fn view(
    source: &impl ProjectReader,
    codec: &impl ImageCodec,
    sink: &impl ViewSink,
    request: &ViewRequest,
) -> Result<SavedView, Error> {
    let project = source.read_project()?;
    let reference = &project.image;
    // 余白込みの範囲と倍率は、画像の大きさ（project.json の幅と高さ）だけで決まる。blob を読む前に、頼み方の誤りを断る。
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

    // encode は、幅と高さの下位1バイトの後ろに画素を並べたバイト列にする（受け取った画像を確かめるため）。
    struct FakeCodec;

    // 読む側の偽物。read_blob に渡された長さを覚える。
    struct FakeSource {
        asked_len: Cell<Option<usize>>,
        blob: Vec<u8>,
        project: Result<Project, Error>,
    }

    // 記録の偽物。呼ばれるたびに、受け取った PNG と記録を覚える。fail が Some なら、その失敗を返す。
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

    // 4×2 画素。画素 i の赤が i*10。
    fn pixels() -> Vec<u8> {
        (0..8_u8).flat_map(|i| [i * 10, 0, 0, 255]).collect()
    }

    fn source() -> FakeSource {
        let pixels = pixels();
        FakeSource {
            asked_len: Cell::new(None),
            project: Ok(Project {
                checkpoints: Vec::new(),
                image: ImageRef {
                    blob: blake3_hex(&pixels),
                    height: 2,
                    width: 4,
                },
                last_seq: 3,
                next_region: 1,
                project_revision: 7,
                regions: Vec::new(),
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

    // 画像全体を、そのままの大きさで写す頼み方。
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

        // (1,1) と (2,1) は画素 5 と 6（赤 50 と 60）。2 倍の最近傍なので、4×2 画素になる。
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

        // 余白 1 で (0,0)〜 幅 4・高さ 2 に切り詰められる。倍率 2 なら 8×4。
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
