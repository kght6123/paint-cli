use crate::error::Error;
use crate::fill::{Filled, Target, apply_to_region, image_error, preview_for_region};
use crate::region::RegionPreview;
use crate::store::{LogLine, ProjectReader, Store};
use paint_domain::fill::Rgba;
use paint_domain::gradient::{GradientError, Shape, check_gradient, gradient_image};
use paint_domain::region::Point;

// gradient の頼み方。colors は start から end までに等間隔で並べる色（2〜16 色）、shape は色の位置の決め方。
pub struct Gradient {
    pub colors: Vec<Rgba>,
    pub end: Point,
    pub expected_revision: Option<u64>,
    pub region: String,
    pub shape: Shape,
    pub start: Point,
}

/// 範囲を、移り変わる色で塗って、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。範囲の外とぼかしの外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob か範囲が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、色の数・座標・向きが不正なとき（2）、project.json が壊れているとき（1）、保存に失敗したとき。
pub fn gradient(
    store: &mut (impl Store + ProjectReader),
    request: &Gradient,
) -> Result<Filled, Error> {
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };

    apply_to_region(
        store,
        target,
        None,
        |image, mask| {
            gradient_image(
                image,
                mask,
                &request.colors,
                request.shape,
                request.start,
                request.end,
            )
            .map_err(gradient_error)
        },
        |image, region, seq| LogLine::Gradient {
            colors: request.colors.clone(),
            end: request.end,
            image,
            region,
            seq,
            shape: request.shape,
            start: request.start,
        },
    )
}

/// 塗ったときの bbox（ぼかしを含む）と触れるタイルの数だけを返す。blob は読まず、何も書かない。
/// # Errors
/// `gradient` と同じ（blob と書き込みの失敗を除く）。
pub fn gradient_preview(
    source: &impl ProjectReader,
    request: &Gradient,
) -> Result<RegionPreview, Error> {
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };
    let preview = preview_for_region(source, target)?;

    // 本番と同じ確かめ（色の数・座標・向き）。画像は作らない。
    check_gradient(&request.colors, request.start, request.end).map_err(gradient_error)?;

    Ok(preview)
}

/// `shape` の名前（`linear` か `radial`）。ログと標準出力の JSON が使う。
#[must_use]
pub fn shape_name(shape: Shape) -> &'static str {
    match shape {
        Shape::Linear => "linear",
        Shape::Radial => "radial",
    }
}

/// 名前（`linear` か `radial`）から `shape` を作る。知らない名前は `None`。
#[must_use]
pub fn parse_shape(name: &str) -> Option<Shape> {
    match name {
        "linear" => Some(Shape::Linear),
        "radial" => Some(Shape::Radial),
        _ => None,
    }
}

// 色の数・座標・向きの誤りは、頼み方の誤り（入力の誤り、終了コード 2）。画像を作れなかったのは内部エラー。
fn gradient_error(error: GradientError) -> Error {
    match error {
        GradientError::BadColorCount => {
            Error::InvalidInput("--colors は 2 色以上 16 色以下にしてください".to_string())
        }
        GradientError::Image(inner) => image_error(inner),
        GradientError::NotFinite => {
            Error::InvalidInput("--start と --end は有限の数にしてください".to_string())
        }
        GradientError::SamePoints => {
            Error::InvalidInput("--start と --end は違う点にしてください".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Gradient, gradient, gradient_preview, parse_shape, shape_name};
    use crate::error::Error;
    use crate::fill::{Fill, fill};
    use crate::op::tests::{MemoryStore, RED, region_op, stored};
    use crate::region::{RegionAdd, region_add};
    use crate::store::{LogLine, ProjectReader};
    use paint_domain::gradient::Shape;

    const BLUE: [u8; 4] = [0, 0, 255, 255];

    // 4×3 の画像の全体を覆う、ぼかし 0 の範囲 r1 を足した保存先。
    fn with_whole_region() -> MemoryStore {
        let mut store = stored();
        let add = RegionAdd {
            expected_revision: None,
            feather: 0.0,
            polygon: vec![(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)],
            smooth: false,
        };
        region_add(&mut store, &add).expect("範囲");
        store
    }

    // 左端から右端へ、赤から青へ塗る頼み方。
    fn request() -> Gradient {
        Gradient {
            colors: vec![RED, BLUE],
            end: (3.5, 1.5),
            expected_revision: None,
            region: "r1".to_string(),
            shape: Shape::Linear,
            start: (0.5, 1.5),
        }
    }

    // いまの画像の画素。
    fn pixels(store: &MemoryStore) -> Vec<u8> {
        let image = store.read_project().expect("読める").image;
        store.blobs.get(&image.blob).expect("blob がある").clone()
    }

    fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
        let at = (y * 4 + x) * 4;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    #[test]
    fn 塗ると画像は新しい_blob_になりログに_gradient_の行が1つ増え版が上がる() {
        let mut store = with_whole_region();
        let before = store.read_project().expect("読める");

        let painted = gradient(&mut store, &request()).expect("塗れる");

        let after = store.read_project().expect("読める");
        assert_eq!(after.project_revision, before.project_revision + 1);
        assert_eq!(after.last_seq, before.last_seq + 1);
        assert_eq!(after.image.blob, painted.blob);
        assert_ne!(after.image.blob, before.image.blob);
        assert_eq!(after.regions, before.regions);
        assert_eq!(
            store.lines.last(),
            Some(&LogLine::Gradient {
                colors: vec![RED, BLUE],
                end: (3.5, 1.5),
                image: after.image,
                region: "r1".to_string(),
                seq: before.last_seq + 1,
                shape: Shape::Linear,
                start: (0.5, 1.5),
            })
        );
    }

    #[test]
    fn 両端の色は指定どおりで_真ん中はその間の色になる() {
        let mut store = with_whole_region();

        gradient(&mut store, &request()).expect("塗れる");

        let painted = pixels(&store);
        for y in 0..3 {
            assert_eq!(pixel(&painted, 0, y), RED, "左端 {y}");
            assert_eq!(pixel(&painted, 3, y), BLUE, "右端 {y}");
        }
        let middle = pixel(&painted, 1, 1);
        assert!(middle[0] > 0 && middle[0] < 255, "{middle:?}");
        assert!(middle[2] > 0 && middle[2] < 255, "{middle:?}");
    }

    #[test]
    fn 全部同じ色なら_fill_と同じ画像になる() {
        let mut by_gradient = with_whole_region();
        let mut by_fill = with_whole_region();
        let color = [10, 200, 90, 128];

        for shape in [Shape::Linear, Shape::Radial] {
            let same = Gradient {
                colors: vec![color; 3],
                shape,
                ..request()
            };
            gradient(&mut by_gradient, &same).expect("塗れる");
            fill(
                &mut by_fill,
                &Fill {
                    color,
                    expected_revision: None,
                    region: "r1".to_string(),
                },
            )
            .expect("塗れる");

            assert_eq!(pixels(&by_gradient), pixels(&by_fill), "{shape:?}");
        }
    }

    #[test]
    fn 範囲とぼかしの外の画素は1バイトも変わらない() {
        let mut store = stored();
        region_add_r1(&mut store);
        let before = pixels(&store);

        let painted = gradient(&mut store, &request()).expect("塗れる");

        let after = pixels(&store);
        let bbox = painted.preview.bbox;
        for y in 0..3_usize {
            for x in 0..4_usize {
                let inside = (bbox.x as usize..(bbox.x + bbox.width) as usize).contains(&x)
                    && (bbox.y as usize..(bbox.y + bbox.height) as usize).contains(&y);
                if !inside {
                    assert_eq!(pixel(&after, x, y), pixel(&before, x, y), "({x}, {y})");
                }
            }
        }
        assert_ne!(after, before);
    }

    // 4×3 の画像の中に収まる、ぼかし付きの範囲 r1。
    fn region_add_r1(store: &mut MemoryStore) {
        crate::op::run_op(store, &region_op(Some("r1"))).expect("範囲");
    }

    #[test]
    fn 色の数と座標と向きが不正なら入力の誤りで何も書かない() {
        let store = with_whole_region();
        let bad = [
            Gradient {
                colors: vec![RED],
                ..request()
            },
            Gradient {
                colors: vec![RED; 17],
                ..request()
            },
            Gradient {
                colors: Vec::new(),
                ..request()
            },
            Gradient {
                end: (0.5, 1.5),
                ..request()
            },
            Gradient {
                start: (f64::NAN, 1.5),
                ..request()
            },
            Gradient {
                end: (f64::INFINITY, 1.5),
                ..request()
            },
        ];

        for request in bad {
            let mut tried = store.clone();

            let result = gradient(&mut tried, &request);

            assert!(matches!(result, Err(Error::InvalidInput(_))));
            assert_eq!(tried, store);
        }
    }

    #[test]
    fn 色は2色から16色まで塗れる() {
        for count in [2, 16] {
            let mut store = with_whole_region();
            let many = Gradient {
                colors: vec![RED; count],
                ..request()
            };

            assert!(gradient(&mut store, &many).is_ok(), "{count}");
        }
    }

    #[test]
    fn 知らない範囲は対象なし_違う版は競合で何も書かない() {
        let store = with_whole_region();
        let unknown = Gradient {
            region: "r9".to_string(),
            ..request()
        };
        let wrong = Gradient {
            expected_revision: Some(99),
            ..request()
        };

        let mut tried = store.clone();
        assert!(matches!(
            gradient(&mut tried, &unknown),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            gradient(&mut tried, &wrong),
            Err(Error::Conflict(_))
        ));
        assert_eq!(tried, store);
    }

    #[test]
    fn 期待する版が合えば塗れる() {
        let mut store = with_whole_region();
        let revision = store.read_project().expect("読める").project_revision;
        let right = Gradient {
            expected_revision: Some(revision),
            ..request()
        };

        assert!(gradient(&mut store, &right).is_ok());
    }

    #[test]
    fn プレビューは何も書かずに本番と同じ_bbox_とタイルの数を返す() {
        let store = with_whole_region();
        let mut written = store.clone();

        let preview = gradient_preview(&store, &request()).expect("返る");
        let painted = gradient(&mut written, &request()).expect("塗れる");

        assert_eq!(preview, painted.preview);
        assert_eq!(store, with_whole_region());
    }

    #[test]
    fn プレビューも不正な頼み方と知らない範囲と違う版を断る() {
        let store = with_whole_region();
        let same_points = Gradient {
            end: (0.5, 1.5),
            ..request()
        };
        let one_color = Gradient {
            colors: vec![RED],
            ..request()
        };
        let unknown = Gradient {
            region: "r9".to_string(),
            ..request()
        };
        let wrong = Gradient {
            expected_revision: Some(99),
            ..request()
        };

        assert!(matches!(
            gradient_preview(&store, &same_points),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            gradient_preview(&store, &one_color),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            gradient_preview(&store, &unknown),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            gradient_preview(&store, &wrong),
            Err(Error::Conflict(_))
        ));
    }

    #[test]
    fn 形の名前は_linear_と_radial_で行き来できる() {
        for shape in [Shape::Linear, Shape::Radial] {
            assert_eq!(parse_shape(shape_name(shape)), Some(shape));
        }
        assert_eq!(parse_shape("conic"), None);
        assert_eq!(parse_shape("Linear"), None);
    }
}
