use crate::error::Error;
// blob の長さを数える関数と、ハッシュを確かめて画像にする関数（fill と同じ部品）。
use crate::export::{expected_len, verified_image};
// 結果の型は fill と同じ（blob・bbox とタイルの数・版）。
use crate::fill::{Filled, image_error, region_density, within_region};
// record は blob → ログ → project.json の順に書く部品。ensure_expected_revision は版の確かめ。NewBlob は新しく書く blob。
use crate::record::{NewBlob, ensure_expected_revision, record};
// dry-run の結果（bbox とタイルの数）の型。
use crate::region::RegionPreview;
// 保存の約束（Store・ProjectReader）と、保存する形（ImageRef・LogLine・Project）。
use crate::store::{ImageRef, LogLine, Project, ProjectReader, Store};
// paint-domain の関数。点を全部通る曲線を、折れ線の点の並びにする。
use paint_domain::curve::curve_points;
// fill_image は、マスクの強さで色を重ねて、新しい画像にする。
use paint_domain::fill::{Rgba, fill_image};
use paint_domain::hash::blake3_hex;
// Mask は被覆率のマスク、Point は (f64, f64)、tile_count は触れるタイルの数。
use paint_domain::region::{Mask, Point, tile_count};
// 折れ線と太さから、線のマスクを作る。
use paint_domain::stroke::stroke_mask;

// stroke の頼み方。points は曲線が通る点、widths は太さ（直径、px）、feather はぼかしの σ（px）。
// Fill と同じ形の、頼み方の struct。pub は外からも使える。
pub struct Stroke {
    // Rgba は [u8; 4] の別名。Option<u64> は、あるか無いか。Vec<T> は、伸びる並び。
    pub color: Rgba,
    pub expected_revision: Option<u64>,
    pub feather: f64,
    pub points: Vec<Point>,
    pub region: Option<String>,
    pub widths: Vec<f64>,
}

/// 線を引いて、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。線とぼかしの外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob か `--region` の範囲が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、点・太さ・feather が不正・計算の量が上限を超える・変わる所が画像（と範囲）に届かないとき（2）、保存に失敗したとき。
// fill と同じ受け取り方。&mut は書き換える借り方、impl A + B は 2 つの約束を両方満たす型、&Stroke は借りて読むだけ。
pub fn stroke(store: &mut (impl Store + ProjectReader), request: &Stroke) -> Result<Filled, Error> {
    // ? は、Err ならここで関数を抜けて Err を返す。成功なら中の値。
    let project = store.read_project()?;
    // 組（タプル）を 2 つの変数に分ける。mask は線の被覆率、preview は bbox とタイルの数。版の確かめも plan の中でする。
    let (line, preview) = plan(&project, request)?;
    // blob のあるべき長さ（幅×高さ×4）。
    let expected = expected_len(&project.image)?;
    // 長さが違うファイルは、読む側が断る。
    let pixels = store.read_blob(&project.image.blob, expected)?;
    // BLAKE3 が名前と合うか確かめてから画像にする（違えば終了コード5）。
    let image = verified_image(&project.image, pixels)?;
    // マスクの強さで色を重ねる。map_err は Err の中身だけ変える。関数の名前（image_error）をそのまま渡せる。
    let mask = scoped(&project, request, line)?;
    let painted = fill_image(&image, &mask, request.color).map_err(image_error)?;
    // 新しい blob の名前は、画素の BLAKE3。
    let hash = blake3_hex(painted.pixels());
    // project.json に書く、新しい画像の参照。
    let reference = ImageRef {
        // clone は複製。hash は、このあとも使う。
        blob: hash.clone(),
        height: project.image.height,
        width: project.image.width,
    };
    // ログの行に渡す複製。reference は record に渡して使う。
    let line_image = reference.clone();
    // 書く blob は 1 つだけの配列。hash と画素は借りて渡す（&）。
    let blobs = [NewBlob {
        hash: &hash,
        pixels: painted.pixels(),
    }];

    // record に、通し番号 seq を受け取ってログの行を作るクロージャ（|seq| ...）を渡す。
    let next = record(store, &project, &blobs, reference, |seq| LogLine::Stroke {
        color: request.color,
        feather: request.feather,
        image: line_image,
        // request は借りているので、clone で持ち主のある Vec にする（widths も同じ）。
        points: request.points.clone(),
        region: request.region.clone(),
        seq,
        widths: request.widths.clone(),
    })?;

    // 最後の式（; なし）が戻り値。Ok(...) で成功を返す。
    Ok(Filled {
        // hash は、ここで持ち主ごと渡す（もう使わない）。
        blob: hash,
        preview,
        project_revision: next.project_revision,
    })
}

/// 線を引いたときの bbox（ぼかしを含む）と触れるタイルの数だけを返す。blob は読まず、何も書かない。
/// # Errors
/// `stroke` と同じ（blob と書き込みの失敗を除く）。
pub fn stroke_preview(
    // 読む約束だけを受け取るので、何も書けない。
    source: &impl ProjectReader,
    request: &Stroke,
) -> Result<RegionPreview, Error> {
    let project = source.read_project()?;
    // _ は、使わない値（mask）を捨てる印。
    let (_, preview) = plan(&project, request)?;

    Ok(preview)
}

// 版を確かめてから、線のマスクと bbox を作る。確かめは実行の文なので、let の並びとは別の関数に分ける。
fn plan(project: &Project, request: &Stroke) -> Result<(Mask, RegionPreview), Error> {
    // 版が違えばここで断る（終了コード4）。値は無いので、失敗のときだけ関数を抜ける。
    ensure_expected_revision(project, request.expected_revision)?;

    // 最後の式が戻り値。
    shape(project, request)
}

// 点の数の上限と同じ点の連続は、曲線にする段で断る。マスクの bbox が無ければ、線が画像に届かない。
fn shape(project: &Project, request: &Stroke) -> Result<(Mask, RegionPreview), Error> {
    // 点を折れ線にする。CurveError は、? が From<CurveError> で Error に直す（error.rs）。
    let line = curve_points(&request.points)?;
    // 折れ線・太さ・ぼかし・画像の大きさから、線のマスクを作る。StrokeError も ? が Error に直す。
    let mask = stroke_mask(
        &line,
        &request.widths,
        request.feather,
        project.image.width,
        project.image.height,
    )?;
    // let Some(x) = 式 else { } は、Some のときだけ x に取り出し、None なら else の中で抜ける。値のある画素が無ければ None。
    let reach = within_region(project, request.region.as_deref(), mask.bounds())?;
    let Some(bbox) = reach else {
        // 線が画像に届かない（--region を付けたときは、範囲との重なりが無い）。return は、ここで関数を抜けて値を返す。
        return Err(Error::InvalidInput(
            "線が画像（--region を付けたときは範囲）の外です（ぼかしの分を含めても届きません）"
                .to_string(),
        ));
    };

    Ok((
        mask,
        RegionPreview {
            bbox,
            // bbox は Copy なので、上の bbox, と 2 回使える。上の bbox, は「bbox: bbox」の縮めた書き方。
            tiles: tile_count(bbox),
        },
    ))
}

// 線の被覆率に、範囲の濃さを掛ける。--region を付けなければ、そのまま。
fn scoped(project: &Project, request: &Stroke, line: Mask) -> Result<Mask, Error> {
    let Some(id) = &request.region else {
        return Ok(line);
    };

    Ok(line.product(&region_density(project, id)?))
}

#[cfg(test)]
mod tests {
    use super::{Stroke, stroke, stroke_preview};
    use crate::error::Error;
    // テストの偽物が満たす約束と、保存する形。
    use crate::store::{ImageRef, LogLine, Project, ProjectReader, Region, Store};
    use paint_domain::hash::blake3_hex;
    // Cell は、借りたままでも中身を入れ替えられる入れ物（RefCell より軽く、Copy の値用）。blob を読んだ回数を数える。
    use std::cell::Cell;

    // const は、変わらない値。型を必ず書く。u32 は 32 ビットの符号なし整数。
    const WIDTH: u32 = 40;
    const HEIGHT: u32 = 20;
    // [u8; 4] は、u8 が 4 つの配列（R・G・B・A）。
    const BACK: [u8; 4] = [50, 60, 70, 255];

    // 保存の偽物。blob（元の画素）を 1 つ持ち、書かれた blob・行・project と、呼ばれた段の順と、blob を読んだ回数を記録する。
    // Default を derive すると、FakeStore::default() で、全部の項目が既定値（0・空・None）の値を作れる。
    #[derive(Default)]
    struct FakeStore {
        blob: Vec<u8>,
        // Cell<u32>: .get() で値を読み、.set(値) で書く。&self のメソッドの中でも書き換えられる。
        blob_reads: Cell<u32>,
        // &'static str は、プログラムの最後まである文字（直接書いた "..."）。
        calls: Vec<&'static str>,
        lines: Vec<LogLine>,
        project: Option<Project>,
        // (名前, 画素) の組の Vec。
        put: Vec<(String, Vec<u8>)>,
    }

    // impl 約束 for 型 は、その型が約束を満たすことを書く。FakeStore を、読む側の保存先として使えるようにする。
    impl ProjectReader for FakeStore {
        // &self は読むだけの借り方。先頭が _ の引数は使わない印。
        fn read_blob(&self, _hash: &str, _expected_len: usize) -> Result<Vec<u8>, Error> {
            // 読んだ回数を 1 増やす。Cell なので &self でも書き換えられる。
            self.blob_reads.set(self.blob_reads.get() + 1);
            Ok(self.blob.clone())
        }

        fn read_project(&self) -> Result<Project, Error> {
            self.project
                .clone()
                // project は Option。clone で複製し、None のときだけ NotFound のエラーにする。|| は、引数の無いクロージャ。
                .ok_or_else(|| Error::NotFound("project.json".to_string()))
        }
    }

    // 書く側の約束。呼ばれた段の名前を、順に calls に残す。
    impl Store for FakeStore {
        // &mut self は、書き換える借り方。
        fn discard_unconfirmed(&mut self, _last_seq: u64) -> Result<(), Error> {
            // push は、Vec の末尾に足す。
            self.calls.push("truncate");
            Ok(())
        }

        // Result<(), Error> の () は「返す値は無い」。成功は Ok(())。
        fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
            self.calls.push("log");
            // line は借りているので、clone で複製して持つ。
            self.lines.push(line.clone());
            Ok(())
        }

        fn commit(&mut self) -> Result<(), Error> {
            self.calls.push("commit");
            Ok(())
        }

        fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error> {
            self.calls.push("blob");
            // to_string・to_vec は、借りた文字・バイト列から、持ち主のある String・Vec を作る。( , ) の組にして足す。
            self.put.push((hash.to_string(), pixels.to_vec()));
            Ok(())
        }

        fn write_project(&mut self, project: &Project) -> Result<(), Error> {
            self.calls.push("project");
            // Some(...) で包んで、Option の project に入れる。
            self.project = Some(project.clone());
            Ok(())
        }
    }

    // 全部が不透明な (50, 60, 70) の画像のプロジェクト。版 3、通し番号 2。
    fn stored() -> FakeStore {
        // repeat(n) は、4 バイトの BACK を n 回つなげた Vec<u8>。as usize は、数の型を usize に変える。
        let blob = BACK.repeat((WIDTH * HEIGHT) as usize);
        FakeStore {
            project: Some(Project {
                // Vec::new() は、空の Vec。
                checkpoints: Vec::new(),
                image: ImageRef {
                    // 名前は、画素のハッシュ。
                    blob: blake3_hex(&blob),
                    height: HEIGHT,
                    width: WIDTH,
                },
                last_seq: 2,
                next_region: 1,
                project_revision: 3,
                regions: Vec::new(),
            }),
            blob,
            // ..式 は、残りの項目を別の値（既定値）から引き継ぐ。blob と project だけを決める。
            ..FakeStore::default()
        }
    }

    // y = 10 を、x = 8 から 32 まで引く、太さ 4 の赤い線。
    fn red() -> Stroke {
        Stroke {
            color: [255, 0, 0, 255],
            expected_revision: None,
            feather: 0.0,
            // vec![...] で Vec を作る。(x, y) の組が 2 つ。
            points: vec![(8.0, 10.0), (32.0, 10.0)],
            region: None,
            widths: vec![4.0],
        }
    }

    // &[u8] は、バイト列を借りたもの。(x, y) の画素の 4 バイトを、配列で返す。
    fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
        // 画素 1 つは 4 バイト。位置は (y × 幅 + x) × 4。
        let at = ((y * WIDTH + x) * 4) as usize;
        // pixels[番号] で 1 バイトを読む。4 つ集めて配列にして返す（最後の式）。
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    #[test]
    fn 線を引くと_blob_ログ_project_の順に書き画像は新しい_blob_になる() {
        let mut store = stored();

        // expect は、Err ならメッセージ付きでテストを失敗させ、Ok なら中の値を返す。&red() は、作った値を借りて渡す。
        let drawn = stroke(&mut store, &red()).expect("引ける");

        // Vec と配列を == で比べる。呼ばれた段の順の確かめ。
        assert_eq!(store.calls, ["truncate", "blob", "log", "project"]);
        // Option の expect。None なら失敗。
        let project = store.project.expect("書かれている");
        // 組どうしの比べ。
        assert_eq!((project.last_seq, project.project_revision), (3, 4));
        assert_eq!(drawn.project_revision, 4);
        assert_eq!(project.image.blob, drawn.blob);
    }

    #[test]
    fn 線の中は塗った色で線の外の画素は元のバイトのまま() {
        let mut store = stored();

        stroke(&mut store, &red()).expect("引ける");

        // first() は先頭の要素（Option）。clone で複製して、組を (_, pixels) に分ける。_ は使わない印。
        let (_, pixels) = store.put.first().expect("blob が書かれた").clone();
        assert_eq!(pixel(&pixels, 20, 9), [255, 0, 0, 255]);
        assert_eq!(pixel(&pixels, 20, 10), [255, 0, 0, 255]);
        // 組の配列を、(x, y) に分けて 1 つずつ取り出す。
        for (x, y) in [(20, 7), (20, 12), (2, 10), (38, 10), (0, 0), (39, 19)] {
            // 最後の "..." は、失敗したときに出す文。{x} は変数を埋める。
            assert_eq!(pixel(&pixels, x, y), BACK, "({x}, {y})");
        }
    }

    #[test]
    // ログに足された行が 1 つだけで、中身が頼んだとおりか。
    fn ログの行は元の点と太さと色とぼかしと結果の画像と通し番号を持つ() {
        let mut store = stored();

        let drawn = stroke(&mut store, &red()).expect("引ける");

        assert_eq!(
            store.lines,
            // 足された行を、配列の形で比べる（要素は 1 つ）。
            [LogLine::Stroke {
                color: [255, 0, 0, 255],
                feather: 0.0,
                image: ImageRef {
                    blob: drawn.blob,
                    height: HEIGHT,
                    width: WIDTH,
                },
                points: vec![(8.0, 10.0), (32.0, 10.0)],
                region: None,
                seq: 3,
                widths: vec![4.0],
            }]
        );
    }

    #[test]
    fn 結果の範囲はぼかしを含む_bbox_とタイルの数() {
        let mut store = stored();
        let request = Stroke {
            // ..red() は、残りの項目を red() から引き継ぐ（feather だけ変える）。
            feather: 1.0,
            ..red()
        };

        let drawn = stroke(&mut store, &request).expect("引ける");

        // 線を囲む四角は x 5〜34、y 7〜12（縁の被覆率を数える 1 画素の余白つき）。ぼかしの半径 3 だけ広がる。
        let bbox = drawn.preview.bbox;
        // 4 つの組で比べる。
        assert_eq!((bbox.x, bbox.y, bbox.width, bbox.height), (2, 4, 35, 11));
        assert_eq!(drawn.preview.tiles, 1);
    }

    #[test]
    fn 不正な点と太さとぼかしは入力の誤りで何も書かず_blob_も読まない() {
        // 不正な頼みの配列。どれも red() の一部だけを変える。
        let bad = [
            Stroke {
                // 同じ点が続く。
                points: vec![(1.0, 1.0), (1.0, 1.0), (9.0, 9.0)],
                ..red()
            },
            Stroke {
                // vec![値; 個数] は、同じ値を個数だけ並べる。点が 1001 個（上限は 1000）。
                points: vec![(1.0, 1.0); 1001],
                ..red()
            },
            Stroke {
                // 太さが 0（全部 0 は不可）。
                widths: vec![0.0],
                ..red()
            },
            Stroke {
                // 太さが上限（1000）より大きい。
                widths: vec![1001.0],
                ..red()
            },
            Stroke {
                // 太さが負。
                widths: vec![-1.0],
                ..red()
            },
            Stroke {
                points: vec![(5.0, 5.0)],
                // 点が 1 つなのに、太さが 2 個。
                widths: vec![2.0, 3.0],
                ..red()
            },
            Stroke {
                // ぼかしが負。
                feather: -1.0,
                ..red()
            },
        ];

        // 配列を 1 つずつ取り出す。
        for request in bad {
            let mut store = stored();

            // ? も expect も付けず、Result のまま受け取る。
            let result = stroke(&mut store, &request);

            // matches!(値, 形) は、値がその形かを true / false で返す。Err(Error::InvalidInput(_)) は入れ子の形。
            assert!(matches!(result, Err(Error::InvalidInput(_))));
            // 何も書いていない（呼ばれた段が 0 個）。
            assert!(store.calls.is_empty());
            // blob も 1 回も読んでいない。
            assert_eq!(store.blob_reads.get(), 0);
        }
    }

    #[test]
    fn 線が画像に届かなければ入力の誤りで何も書かない() {
        let mut store = stored();
        let request = Stroke {
            // 画像（40×20）の外。
            points: vec![(500.0, 500.0), (600.0, 500.0)],
            ..red()
        };

        let result = stroke(&mut store, &request);

        assert!(matches!(result, Err(Error::InvalidInput(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn 期待する版が違えば競合で何も書かず_blob_も読まない() {
        let mut store = stored();
        let request = Stroke {
            // Some(9) は「版 9 のはず」という指定。実際は 3。
            expected_revision: Some(9),
            ..red()
        };

        let result = stroke(&mut store, &request);

        assert!(matches!(result, Err(Error::Conflict(_))));
        assert!(store.calls.is_empty());
        assert_eq!(store.blob_reads.get(), 0);
    }

    #[test]
    fn blob_の中身がハッシュと違えば何も書かない() {
        let mut store = stored();
        // blob の最初のバイトの最下位ビットを反転して、名前（ハッシュ）と合わなくする。
        store.blob[0] ^= 1;

        let result = stroke(&mut store, &red());

        assert!(matches!(result, Err(Error::HashMismatch(_))));
        assert!(store.calls.is_empty());
    }

    #[test]
    fn プロジェクトが無ければ対象なし() {
        // プロジェクトの無い、空の保存先。
        let mut store = FakeStore::default();

        let result = stroke(&mut store, &red());

        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn プレビューは_blob_を読まず何も書かずに_bbox_とタイルの数を返す() {
        // mut を付けない。dry-run は書かないので、書き換えない借り方で足りる。
        let store = stored();

        // stroke_preview は、読む約束だけを受け取る。
        let preview = stroke_preview(&store, &red()).expect("返る");

        // 線の左端は 8 − 太さの半分 2 = 6。縁の被覆率を数える 1 画素の余白がつくので、bbox は x = 5 から幅 29。
        assert_eq!((preview.bbox.x, preview.bbox.width), (5, 29));
        assert_eq!(preview.tiles, 1);
        assert_eq!(store.blob_reads.get(), 0);
        assert!(store.calls.is_empty());
    }

    #[test]
    fn プレビューも不正な頼み方と違う版と届かない線は断る() {
        let store = stored();
        // 3 つの頼み方を作って、断り方（種類）を確かめる。
        let wrong_revision = Stroke {
            expected_revision: Some(9),
            ..red()
        };
        let outside = Stroke {
            points: vec![(500.0, 500.0)],
            ..red()
        };
        let no_width = Stroke {
            widths: vec![0.0],
            ..red()
        };

        assert!(matches!(
            // 版が違えば Conflict（競合）。
            stroke_preview(&store, &wrong_revision),
            Err(Error::Conflict(_))
        ));
        assert!(matches!(
            // 画像の外の線は InvalidInput。
            stroke_preview(&store, &outside),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            // 太さが 0 でも InvalidInput。
            stroke_preview(&store, &no_width),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn 半透明の線が自分と重なっても重なった所は濃くならない() {
        let mut once = stored();
        let mut twice = stored();
        // 太さ 3 の線の縁（y = 11 の画素）の被覆率は 0.5。足し合わせるなら 2 回で 1.0 になる。
        let there = Stroke {
            color: [255, 0, 0, 128],
            widths: vec![3.0],
            ..red()
        };
        // 右へ行って、同じ道を戻る線。
        let back = Stroke {
            color: [255, 0, 0, 128],
            points: vec![(8.0, 10.0), (32.0, 10.0), (8.5, 10.0)],
            widths: vec![3.0],
            ..red()
        };

        stroke(&mut once, &there).expect("引ける");
        stroke(&mut twice, &back).expect("引ける");

        // 書かれた blob（画素）を取り出す。
        let (_, a) = once.put.first().expect("blob").clone();
        let (_, b) = twice.put.first().expect("blob").clone();
        // 縁の画素が、1 回引いたときと同じ色（濃くならない）。
        assert_eq!(pixel(&a, 20, 11), pixel(&b, 20, 11));
        // assert_ne! は、等しくないことの確かめ。縁は、芯（y = 10）より薄い。
        assert_ne!(pixel(&a, 20, 11), pixel(&a, 20, 10));
        // 元の色のままでもない。
        assert_ne!(pixel(&a, 20, 11), BACK);
    }

    // 範囲 r1（x 10〜20、y 5〜15 の四角、ぼかしなし）を持つ保存先。
    fn stored_with_region() -> FakeStore {
        let mut store = stored();
        if let Some(project) = store.project.as_mut() {
            project.regions.push(Region {
                feather: 0.0,
                id: "r1".to_string(),
                polygon: vec![(10.0, 5.0), (20.0, 5.0), (20.0, 15.0), (10.0, 15.0)],
            });
        }
        store
    }

    fn in_r1() -> Stroke {
        Stroke {
            region: Some("r1".to_string()),
            ..red()
        }
    }

    #[test]
    fn 範囲を付けると範囲の中だけ線が引かれ外は元のバイトのまま() {
        let mut store = stored_with_region();

        stroke(&mut store, &in_r1()).expect("引ける");

        let (_, pixels) = store.put.first().expect("blob が書かれた").clone();
        assert_eq!(pixel(&pixels, 15, 10), [255, 0, 0, 255]);
        assert_eq!(pixel(&pixels, 10, 10), [255, 0, 0, 255]);
        for (x, y) in [(9, 10), (20, 10), (25, 10), (15, 4), (15, 15)] {
            assert_eq!(pixel(&pixels, x, y), BACK, "({x}, {y})");
        }
    }

    #[test]
    fn 範囲を付けたときのログの行は範囲の_id_を持つ() {
        let mut store = stored_with_region();

        stroke(&mut store, &in_r1()).expect("引ける");

        assert!(matches!(
            store.lines.last(),
            Some(LogLine::Stroke { region: Some(id), .. }) if id == "r1"
        ));
    }

    #[test]
    fn 範囲を付けたときの_bbox_は線と範囲の重なりでプレビューも本番も同じ() {
        let mut store = stored_with_region();

        let preview = stroke_preview(&store, &in_r1()).expect("返る");
        let drawn = stroke(&mut store, &in_r1()).expect("引ける");

        // 線は x 5〜、範囲は x 10〜20、y 5〜15。重なりは x 10 から幅 10、y 8 から高さ 5（線は y 8〜12 と縁の 1 画素）。
        assert_eq!((preview.bbox.x, preview.bbox.width), (10, 10));
        assert_eq!(preview, drawn.preview);
    }

    #[test]
    fn 無い範囲は対象なしで何も書かず線が範囲に重ならなければ入力の誤り() {
        let mut store = stored_with_region();
        let missing = Stroke {
            region: Some("r9".to_string()),
            ..red()
        };
        let apart = Stroke {
            points: vec![(2.0, 18.0), (36.0, 18.0)],
            ..in_r1()
        };

        assert!(matches!(
            stroke(&mut store, &missing),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            stroke(&mut store, &apart),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            stroke_preview(&store, &apart),
            Err(Error::InvalidInput(_))
        ));
        assert!(store.calls.is_empty());
    }
}
