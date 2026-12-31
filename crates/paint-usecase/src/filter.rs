// filter hdr（Phase 3 の 5）。色の計算（paint-domain の hdr）と、範囲で混ぜて 8bit に丸める所（adjust）を、ここでつなぐ。
// curve・levels・blur・hsl も、同じ Scope（範囲か全体か）を使う。
use crate::error::Error;
use crate::export::{expected_len, verified_image};
use crate::fill::{Filled, Target, image_error, preview_in_project, region_density};
use crate::record::{NewBlob, ensure_expected_revision, record};
use crate::region::RegionPreview;
use crate::store::{ImageRef, LogLine, Project, ProjectReader, Store};
use paint_domain::adjust::mix_colors;
use paint_domain::hash::blake3_hex;
use paint_domain::hdr::{HdrError, MAX_STRENGTH, MIN_STRENGTH, check_request, hdr_colors};
use paint_domain::image::Image;
use paint_domain::region::{Bounds, Mask, tile_count};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilterName {
    Hdr,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Scope {
    All,
    Region(String),
}

pub struct Filter {
    pub expected_revision: Option<u64>,
    pub name: FilterName,
    pub scope: Scope,
    pub strength: u32,
}

impl FilterName {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Hdr => "hdr",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        (text == "hdr").then_some(Self::Hdr)
    }
}

pub fn filter(store: &mut (impl Store + ProjectReader), request: &Filter) -> Result<Filled, Error> {
    let project = store.read_project()?;
    let preview = plan(&project, request)?;
    let expected = expected_len(&project.image)?;
    let pixels = store.read_blob(&project.image.blob, expected)?;
    let image = verified_image(&project.image, pixels)?;
    let density = density_of(&project, &request.scope)?;
    let mixed = mixed_image(&image, request, density.as_ref())?;
    let hash = blake3_hex(mixed.pixels());
    let reference = ImageRef {
        blob: hash.clone(),
        height: project.image.height,
        width: project.image.width,
    };
    let line_image = reference.clone();
    let blobs = [NewBlob {
        hash: &hash,
        pixels: mixed.pixels(),
    }];

    let next = record(store, &project, &blobs, reference, |seq| LogLine::Filter {
        image: line_image,
        name: request.name,
        scope: request.scope.clone(),
        seq,
        strength: request.strength,
    })?;

    Ok(Filled {
        blob: hash,
        preview,
        project_revision: next.project_revision,
    })
}

pub fn filter_preview(
    source: &impl ProjectReader,
    request: &Filter,
) -> Result<RegionPreview, Error> {
    let project = source.read_project()?;

    plan(&project, request)
}

fn plan(project: &Project, request: &Filter) -> Result<RegionPreview, Error> {
    ensure_expected_revision(project, request.expected_revision)?;
    check_request(project.image.width, project.image.height, request.strength)
        .map_err(hdr_error)?;

    shape(project, &request.scope)
}

fn shape(project: &Project, scope: &Scope) -> Result<RegionPreview, Error> {
    let bbox = match scope {
        Scope::All => Bounds {
            height: project.image.height,
            width: project.image.width,
            x: 0,
            y: 0,
        },
        Scope::Region(id) => {
            let target = Target {
                expected_revision: None,
                region: id,
            };

            preview_in_project(project, target)?.bbox
        }
    };

    Ok(RegionPreview {
        bbox,
        tiles: tile_count(bbox),
    })
}

fn density_of(project: &Project, scope: &Scope) -> Result<Option<Mask>, Error> {
    match scope {
        Scope::All => Ok(None),
        Scope::Region(id) => region_density(project, id).map(Some),
    }
}

fn mixed_image(image: &Image, request: &Filter, density: Option<&Mask>) -> Result<Image, Error> {
    let colors = match request.name {
        FilterName::Hdr => hdr_colors(image, request.strength).map_err(hdr_error)?,
    };

    mix_colors(image, &colors, density).map_err(image_error)
}

fn hdr_error(error: HdrError) -> Error {
    match error {
        HdrError::StrengthOutOfRange => Error::InvalidInput(format!(
            "--strength は {MIN_STRENGTH} 以上 {MAX_STRENGTH} 以下の整数にしてください"
        )),
        HdrError::TooLarge => {
            Error::InvalidInput("計算する四角が大きすぎます（33,554,432 画素まで）".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Filter, FilterName, Scope, filter, filter_preview};
    use crate::error::Error;
    use crate::init::init;
    use crate::op::tests::MemoryStore;
    use crate::region::{RegionAdd, region_add};
    use crate::store::{ImageRef, LogLine, ProjectReader};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;

    const WIDTH: u32 = 24;
    const HEIGHT: u32 = 16;

    fn picture() -> Image {
        let pixels = (0..WIDTH * HEIGHT)
            .flat_map(|i| {
                let (x, y) = (i % WIDTH, i / WIDTH);
                let alpha = if (x + y) % 9 == 0 { 0 } else { 255 };
                [
                    (x * 10 + 20) as u8,
                    (y * 12 + 30) as u8,
                    (120 + x * 3 + y) as u8,
                    alpha,
                ]
            })
            .collect();

        Image::new(WIDTH, HEIGHT, pixels).expect("作れる")
    }

    fn stored() -> MemoryStore {
        let mut store = MemoryStore::default();
        init(&mut store, "test", &picture()).expect("init できる");
        let add = RegionAdd {
            expected_revision: None,
            feather: 0.0,
            polygon: vec![(4.0, 3.0), (16.0, 3.0), (16.0, 12.0), (4.0, 12.0)],
            smooth: false,
        };
        region_add(&mut store, &add).expect("範囲を足せる");
        store
    }

    fn request(scope: Scope) -> Filter {
        Filter {
            expected_revision: None,
            name: FilterName::Hdr,
            scope,
            strength: 100,
        }
    }

    fn current(store: &MemoryStore) -> Vec<u8> {
        let image = store.read_project().expect("読める").image;
        store.blobs.get(&image.blob).expect("blob がある").clone()
    }

    fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
        let at = ((y * WIDTH + x) * 4) as usize;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    #[test]
    fn 全体にかけると新しい_blob_が書かれ版と通し番号が進み透明度は変わらない() {
        let mut store = stored();
        let before = store.read_project().expect("読める");
        let original = current(&store);

        let done = filter(&mut store, &request(Scope::All)).expect("かけられる");

        let project = store.read_project().expect("読める");
        assert_eq!(project.project_revision, before.project_revision + 1);
        assert_eq!(project.last_seq, before.last_seq + 1);
        assert_eq!(project.image.blob, done.blob);
        assert_ne!(done.blob, before.image.blob);
        let after = current(&store);
        assert_eq!(blake3_hex(&after), done.blob);
        for (x, y) in [(0, 0), (3, 4), (23, 15), (9, 9)] {
            assert_eq!(pixel(&after, x, y)[3], pixel(&original, x, y)[3]);
        }
        assert_ne!(after, original);
    }

    #[test]
    fn 範囲を付けても計算は絵の全体で行い範囲の中は全体にかけたときと同じで外は元のバイトのまま() {
        let mut whole = stored();
        let mut part = stored();
        let original = current(&part);

        filter(&mut whole, &request(Scope::All)).expect("かけられる");
        filter(&mut part, &request(Scope::Region("r1".to_string()))).expect("かけられる");

        let (all, inside) = (current(&whole), current(&part));
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let in_region = (4..16).contains(&x) && (3..12).contains(&y);
                let expected = if in_region { &all } else { &original };
                assert_eq!(pixel(&inside, x, y), pixel(expected, x, y), "({x}, {y})");
            }
        }
    }

    #[test]
    fn ログの行は仕上げの名前と強さと範囲か全体と結果の画像と通し番号を持つ() {
        let mut store = stored();
        let done =
            filter(&mut store, &request(Scope::Region("r1".to_string()))).expect("かけられる");
        let all = filter(&mut store, &request(Scope::All)).expect("かけられる");

        let [.., region_line, all_line] = store.lines.as_slice() else {
            panic!("行が足りない");
        };
        let image = |blob: String| ImageRef {
            blob,
            height: HEIGHT,
            width: WIDTH,
        };
        assert_eq!(
            region_line,
            &LogLine::Filter {
                image: image(done.blob),
                name: FilterName::Hdr,
                scope: Scope::Region("r1".to_string()),
                seq: 3,
                strength: 100,
            }
        );
        assert!(matches!(
            all_line,
            LogLine::Filter {
                scope: Scope::All,
                seq: 4,
                ..
            }
        ));
        assert_eq!(
            all_line.clone(),
            LogLine::Filter {
                image: image(all.blob),
                name: FilterName::Hdr,
                scope: Scope::All,
                seq: 4,
                strength: 100,
            }
        );
    }

    #[test]
    fn 結果の範囲は範囲を使うならその四角で全体なら画像全体でプレビューも本番も同じ() {
        let mut store = stored();
        let region = request(Scope::Region("r1".to_string()));
        let whole = request(Scope::All);

        let planned = (
            filter_preview(&store, &region).expect("返る"),
            filter_preview(&store, &whole).expect("返る"),
        );
        let done = (
            filter(&mut store, &region).expect("かけられる"),
            filter(&mut store, &whole).expect("かけられる"),
        );

        assert_eq!(planned.0, done.0.preview);
        assert_eq!(planned.1, done.1.preview);
        assert_eq!(
            (
                planned.0.bbox.x,
                planned.0.bbox.y,
                planned.0.bbox.width,
                planned.0.bbox.height
            ),
            (4, 3, 12, 9)
        );
        assert_eq!(
            (
                planned.1.bbox.x,
                planned.1.bbox.y,
                planned.1.bbox.width,
                planned.1.bbox.height
            ),
            (0, 0, WIDTH, HEIGHT)
        );
    }

    #[test]
    fn 強さが1から100でなければ入力の誤りで無い範囲は対象なしで何も書かない() {
        let mut store = stored();
        let before = store.clone();

        for strength in [0, 101] {
            let bad = Filter {
                strength,
                ..request(Scope::All)
            };
            assert!(matches!(
                filter(&mut store, &bad),
                Err(Error::InvalidInput(_))
            ));
            assert!(matches!(
                filter_preview(&store, &bad),
                Err(Error::InvalidInput(_))
            ));
        }
        let missing = request(Scope::Region("r9".to_string()));
        assert!(matches!(
            filter(&mut store, &missing),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            filter_preview(&store, &missing),
            Err(Error::NotFound(_))
        ));
        assert_eq!(store, before);
    }

    #[test]
    fn 版が違えば競合で何も書かず合えば通る() {
        let mut store = stored();
        let before = store.clone();
        let revision = store.read_project().expect("読める").project_revision;
        let stale = Filter {
            expected_revision: Some(revision + 1),
            ..request(Scope::All)
        };
        let fresh = Filter {
            expected_revision: Some(revision),
            ..request(Scope::All)
        };

        assert!(matches!(
            filter(&mut store, &stale),
            Err(Error::Conflict(_))
        ));
        assert_eq!(store, before);
        assert!(filter(&mut store, &fresh).is_ok());
    }

    #[test]
    fn 仕上げの名前は_hdr_だけ読める() {
        assert_eq!(FilterName::parse("hdr"), Some(FilterName::Hdr));
        assert_eq!(FilterName::parse("sepia"), None);
        assert_eq!(FilterName::Hdr.name(), "hdr");
    }
}
