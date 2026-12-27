use crate::error::Error;
use crate::export::{expected_len, verified_image};
use crate::store::{ImageRef, ProjectReader};
use paint_domain::pick::{Picked, check_point, pick as pick_pixel};

// 色を取った結果。座標と、その画素の色、取った時点の project_revision。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickResult {
    pub picked: Picked,
    pub project_revision: u64,
    pub x: u32,
    pub y: u32,
}

/// 画像の (x, y) の画素の色を、sRGB・線形・OKLab で返す。読むだけで、何も書かない。
/// 順番は、project.json を読む → 座標が画像の中か確かめる → blob を読む → ハッシュを確かめる → 色を取る。座標の誤りは、blob を読む前に断る。
/// # Errors
/// プロジェクトか blob が無いとき（3）、blob の中身がハッシュと違うとき（5）、座標が画像の外のとき（2）、project.json と blob が合わないとき（1）。
pub fn pick(source: &impl ProjectReader, x: u32, y: u32) -> Result<PickResult, Error> {
    let project = source.read_project()?;
    let reference = &project.image;
    let expected = checked_len(reference, x, y)?;
    let pixels = source.read_blob(&reference.blob, expected)?;
    let image = verified_image(reference, pixels)?;
    let picked = pick_pixel(&image, x, y)
        .map_err(|_| Error::Internal("project.json の大きさと画像が合いません".to_string()))?;

    Ok(PickResult {
        picked,
        project_revision: project.project_revision,
        x,
        y,
    })
}

// 座標が画像の中かを先に確かめてから、画素列の長さ（幅×高さ×4）を数える。外なら入力の誤り（2）。blob は読まない。
fn checked_len(reference: &ImageRef, x: u32, y: u32) -> Result<usize, Error> {
    check_point(reference.width, reference.height, x, y).map_err(|_| {
        Error::InvalidInput(format!(
            "座標 ({x}, {y}) は画像の外です（幅 {}、高さ {}。座標は 0 から数えます）",
            reference.width, reference.height
        ))
    })?;
    expected_len(reference)
}

#[cfg(test)]
mod tests {
    use super::pick;
    use crate::error::Error;
    use crate::store::{ImageRef, Project, ProjectReader};
    use paint_domain::hash::blake3_hex;
    use std::cell::Cell;

    // 読む側の偽物。read_blob に渡された長さを覚える。
    struct FakeSource {
        asked_len: Cell<Option<usize>>,
        blob: Vec<u8>,
        project: Result<Project, Error>,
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

    // 2×1 画素。左は赤（不透明）、右は緑（透明度 10）。
    fn source() -> FakeSource {
        let pixels = vec![255, 0, 0, 255, 0, 255, 0, 10];
        FakeSource {
            asked_len: Cell::new(None),
            project: Ok(Project {
                checkpoints: Vec::new(),
                image: ImageRef {
                    blob: blake3_hex(&pixels),
                    height: 1,
                    width: 2,
                },
                last_seq: 3,
                next_region: 1,
                project_revision: 9,
                regions: Vec::new(),
            }),
            blob: pixels,
        }
    }

    #[test]
    fn 指定した座標の色と版を返す() {
        let result = pick(&source(), 1, 0).expect("取れる");

        assert_eq!((result.x, result.y), (1, 0));
        assert_eq!(result.picked.srgb, [0, 255, 0]);
        assert_eq!(result.picked.alpha, 10);
        assert_eq!(result.picked.linear, [0.0, 1.0, 0.0]);
        assert_eq!(result.project_revision, 9);
    }

    #[test]
    fn 画像の外の座標はblobを読まず入力の誤りになる() {
        for (x, y) in [(2, 0), (0, 1), (u32::MAX, u32::MAX)] {
            let source = source();

            let result = pick(&source, x, y);

            assert!(matches!(result, Err(Error::InvalidInput(_))));
            assert_eq!(source.asked_len.get(), None);
        }
    }

    #[test]
    fn blob_を読むときは_project_json_の幅かける高さかける4を長さとして渡す() {
        let source = source();

        pick(&source, 0, 0).expect("取れる");

        assert_eq!(source.asked_len.get(), Some(8));
    }

    #[test]
    fn blob_の中身がハッシュと違えばハッシュ不一致になる() {
        let mut source = source();
        source.blob[0] ^= 1;

        let result = pick(&source, 0, 0);

        assert!(matches!(result, Err(Error::HashMismatch(_))));
    }

    #[test]
    fn プロジェクトが無ければ対象なしになる() {
        let mut source = source();
        source.project = Err(Error::NotFound("プロジェクトがありません".to_string()));

        let result = pick(&source, 0, 0);

        assert!(matches!(result, Err(Error::NotFound(_))));
    }
}
