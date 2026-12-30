// smudge コマンドのユースケース。線に沿って色を引きのばし、新しい画像（blob）にする。
// 計算は paint-domain の smudge_image。画像を作らない確かめと bbox は smudge_reach（本番と --dry-run が同じ関数を通る）。
// use は、他のファイルの名前を使えるようにする（説明済み）。Error は usecase の誤りの種類の enum。
use crate::error::Error;
// { } で複数の名前をまとめて使う（説明済み）。expected_len は blob のあるべき長さ（幅×高さ×4）、verified_image は blob のハッシュを確かめてから画像にする関数（export.rs）。
use crate::export::{expected_len, verified_image};
// Filled は結果の型（blob・bbox とタイルの数・版）、image_error は画像を作れなかったときの内部エラー（stroke と同じ）。
use crate::fill::{Filled, image_error, region_density, within_region};
// NewBlob は書く blob（名前と画素）、ensure_expected_revision は版の確かめ、record は blob → ログ → project.json の順で書く関数。
use crate::record::{NewBlob, ensure_expected_revision, record};
// RegionPreview は、dry-run の結果（bbox とタイルの数）の型。
use crate::region::RegionPreview;
// ImageRef は画像の参照、LogLine はログの行、Project は project.json の中身、ProjectReader と Store は読む約束と書く約束（trait。説明済み）。
use crate::store::{ImageRef, LogLine, Project, ProjectReader, Store};
// paint_domain は別のクレート（計算の側）。blake3_hex は、画素のハッシュを文字にする関数。
use paint_domain::hash::blake3_hex;
// Point は (f64, f64) の組（座標）。tile_count は、bbox が触れるタイルの数を数える関数。
use paint_domain::region::{Point, tile_count};
// MAX_WIDTH と MIN_WIDTH は太さの上限と下限（pub const）、SmudgeError は計算の誤りの種類、smudge_image は画像を作る関数、smudge_reach は画像を作らずに bbox を返す関数。
use paint_domain::smudge::{MAX_WIDTH, MIN_WIDTH, SmudgeError, smudge_image, smudge_reach};

// smudge の頼み方。points は筆が通る点（2 個以上）、width は筆の直径（px）、strength は運ぶ色の残りやすさ（0 より大きく 1 以下）。
// struct は、いくつかの値をまとめる型。pub は外からも使える（stroke の頼み方と同じ形）。項目は名前順に並べる。
pub struct Smudge {
    // Option<u64> は、あるか無いか。None なら、版を確かめない。
    pub expected_revision: Option<u64>,
    // Vec<Point> は、点の並び（筆が通る点）。
    pub points: Vec<Point>,
    // Option<String> は、--region の範囲の id。None なら範囲を使わない。
    pub region: Option<String>,
    // strength と width は f64（64 ビットの小数）。
    pub strength: f64,
    pub width: f64,
}

/// 線に沿って色を引きのばして、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。筆の半径の外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob か `--region` の範囲が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、点・太さ・strength が不正・計算の量が上限を超える・変わる所が画像（と範囲）に届かないとき（2）、保存に失敗したとき。
// &mut (impl Store + ProjectReader) は、書く約束と読む約束の両方を満たす値を、書き換える借り方で受け取る（説明済み）。&Smudge は、借りて読むだけ。成功は Filled、失敗は Error。
pub fn smudge(store: &mut (impl Store + ProjectReader), request: &Smudge) -> Result<Filled, Error> {
    // read_project で project.json を読む。? は Err ならここで抜ける（説明済み）。
    let project = store.read_project()?;
    // 版を確かめて、bbox とタイルの数を求める（下の plan）。書く前に断るので、ここで失敗しても何も書いていない。&project は借りて渡す。
    let preview = plan(&project, request)?;
    // blob を読む前に、あるべき長さを決める。長さが違うファイルは、読む側が先に断る。
    let expected = expected_len(&project.image)?;
    // blob の中身を読む（長さを確かめる）。&project.image.blob は、blob の名前を借りる。
    let pixels = store.read_blob(&project.image.blob, expected)?;
    // ハッシュが名前と合うかを確かめてから画像にする（違えば終了コード 5）。
    let image = verified_image(&project.image, pixels)?;
    // smudge_image は、線に沿って引きのばした新しい画像を返す。&request.points は、request の中の点を借りる。map_err は、Err の中身だけを別の型に変える。smudge_error は、下の関数。関数の名前をそのまま渡せる（説明済み）。
    // --region があれば、範囲の濃さのマスクを作る。
    let density = request
        .region
        .as_deref()
        .map(|id| region_density(&project, id))
        .transpose()?;
    let smeared = smudge_image(
        &image,
        &request.points,
        request.width,
        request.strength,
        density.as_ref(),
    )
    .map_err(smudge_error)?;
    // 新しい blob の名前は、画素の BLAKE3。同じ画素なら同じ名前になる。
    let hash = blake3_hex(smeared.pixels());
    // project.json に書く、新しい画像の参照。ImageRef { 項目: 値, ... } で struct の値を作る。hash.clone() は、文字を複製する。
    let reference = ImageRef {
        blob: hash.clone(),
        height: project.image.height,
        width: project.image.width,
    };
    // reference は record に渡すと使えなくなる（move される）ので、ログの行のために複製しておく。
    let line_image = reference.clone();
    // 書く blob は 1 つだけの配列。hash と画素は借りて渡す（&。stroke と同じ）。
    let blobs = [NewBlob {
        hash: &hash,
        pixels: smeared.pixels(),
    }];

    // record に、通し番号 seq を受け取ってログの行を作るクロージャ（|seq| ...）を渡す（説明済み）。LogLine::Smudge { ... } は、enum の形の値を作る。? で Err ならここで抜け、成功なら、次の project（版が進んだもの）が next に入る。
    let next = record(store, &project, &blobs, reference, |seq| LogLine::Smudge {
        // line_image は、上で複製した参照。クロージャの中へ move される。
        image: line_image,
        // points は Vec なので .clone() で複製する（request は借りているだけで、持ち去れない）。
        points: request.points.clone(),
        region: request.region.clone(),
        // seq は、クロージャの引数をそのまま入れる省略形（説明済み）。
        seq,
        // strength と width は f64 で Copy なので、そのまま値で入る。
        strength: request.strength,
        width: request.width,
    })?;

    // 最後の式。Filled { ... } を Ok で包んで返す。blob は hash の名前。preview は上で作った bbox とタイルの数。
    Ok(Filled {
        blob: hash,
        preview,
        project_revision: next.project_revision,
    })
}

/// 変わりうる所の bbox と触れるタイルの数だけを返す。blob は読まず、画像は作らず、何も書かない。上限の判定は本番と同じ。
/// bbox は、線を囲む四角に筆の半径を足して画像に切ったもの（本番の bbox と同じ）。
/// # Errors
/// `smudge` と同じ（blob と書き込みの失敗を除く）。
// &impl ProjectReader は、読む約束だけを満たす値を借りる。書く約束は受け取らないので、何も書けない（説明済み）。
pub fn smudge_preview(
    source: &impl ProjectReader,
    request: &Smudge,
) -> Result<RegionPreview, Error> {
    // read_project で project.json を読む。blob は読まない。
    let project = source.read_project()?;

    // 最後の式。plan の結果（Result）を、そのまま返す。
    plan(&project, request)
}

// 版を確かめてから、bbox を作る。確かめは実行の文なので、let の並びとは別の関数に分ける。
// 引数の &Project は、読んだ project.json を借りる。Result<RegionPreview, Error> は、bbox とタイルの数か、誤り。
fn plan(project: &Project, request: &Smudge) -> Result<RegionPreview, Error> {
    // 版が違えばここで断る（終了コード 4）。値は無いので、失敗のときだけ関数を抜ける（説明済み）。
    ensure_expected_revision(project, request.expected_revision)?;

    // 最後の式。shape に続きを任せて、その結果を返す。
    shape(project, request)
}

// 入力の確かめ（点・太さ・strength・計算の量）と bbox。bbox が無ければ、変わる所が画像に届かない。
fn shape(project: &Project, request: &Smudge) -> Result<RegionPreview, Error> {
    // 画像の幅と高さの組（タプル）。smudge_reach に渡す大きさ。
    let size = (project.image.width, project.image.height);
    // smudge_reach は、入力の確かめをして、変わりうる四角（Option<Bounds>）を返す。誤りは smudge_error で Error にして、? で抜ける。
    let reach = smudge_reach(&request.points, request.width, request.strength, size)
        .map_err(smudge_error)?;
    // let Some(x) = 式 else { } は、Some のときだけ x に取り出し、None なら else の中で抜ける（説明済み）。None は、筆が画像に届かない印。
    let reach = within_region(project, request.region.as_deref(), reach)?;
    let Some(bbox) = reach else {
        // Error::InvalidInput(文) は、入力の誤り（終了コード 2）。return Err(..) は、ここで関数を抜ける。
        return Err(Error::InvalidInput(
            // .to_string() は、書いた文字（&str）から、持ち主のある String を作る（説明済み）。
            "筆が画像（--region を付けたときは範囲）の外です（筆の半径を含めても届きません）"
                .to_string(),
        ));
    };

    // bbox と、触れるタイルの数を RegionPreview にして返す。bbox は Copy なので、次の行でも使える（説明済み）。
    Ok(RegionPreview {
        bbox,
        tiles: tile_count(bbox),
    })
}

// 計算の誤りを、usecase の誤りにする。入力の誤りは終了コード 2、画像を作れないのは内部エラー（1）。
// 引数の error を値で受け取る（借りない）。match で、形ごとに誤りの種類を変える。
fn smudge_error(error: SmudgeError) -> Error {
    match error {
        // Curve(inner) は、値を持つ形。中の値（inner）を取り出す。Error::from(inner) は、曲線の誤りを Error に変える（From。説明済み）。
        SmudgeError::Curve(inner) => Error::from(inner),
        // Image(inner) は、画像を作れなかった内部エラー（終了コード 1）にする。
        SmudgeError::Image(inner) => image_error(inner),
        // 値を持たない形は、そのまま書く。腕の中が長いので { } で囲む。"--strength は ..." は、入力の誤り（終了コード 2）の文。
        SmudgeError::StrengthOutOfRange => {
            Error::InvalidInput("--strength は 0 より大きく 1 以下にしてください".to_string())
        }
        // TooHeavy は、計算の量が上限を超えた。入力の誤りにする。
        SmudgeError::TooHeavy => Error::InvalidInput("筆の計算が大きすぎます".to_string()),
        // format! は、文字を組み立てるマクロ。{MIN_WIDTH} は、定数をそのまま埋める（{} の中に名前を書ける。説明済み）。
        SmudgeError::WidthOutOfRange => Error::InvalidInput(format!(
            "--width は {MIN_WIDTH} 以上 {MAX_WIDTH} 以下にしてください"
        )),
    }
}

// #[cfg(test)] は、テストのときだけ組み込む印（説明済み）。
#[cfg(test)]
mod tests {
    // use super::{..} は、1 つ上（このファイルの本体）の名前をまとめて使う（説明済み）。
    use super::{Smudge, smudge, smudge_preview};
    // 以下の use は、テストで使う型と関数。MemoryStore は、op.rs のテストの部品（メモリ上の偽の保存先）。init は、画像を入れて始める関数。
    use crate::error::Error;
    use crate::init::init;
    use crate::op::tests::MemoryStore;
    use crate::region::{RegionAdd, region_add};
    use crate::store::{ImageRef, LogLine, ProjectReader};
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;

    // const 名前: 型 = 値; は、ずっと変わらない値（説明済み）。u32 は 32 ビットの整数。[u8; 4] は、4 バイト（赤・緑・青・透明度）の配列。
    const WIDTH: u32 = 60;
    const HEIGHT: u32 = 21;
    const RED: [u8; 4] = [200, 30, 30, 255];
    const BLUE: [u8; 4] = [30, 30, 200, 255];

    // 左の 12 列が赤、残りが青の画像で init した保存先（版 2）。
    // 戻り値は MemoryStore。mut は、あとで書き換える変数の印。
    fn stored() -> MemoryStore {
        // MemoryStore::default() は、空の偽の保存先を作る（Default。説明済み）。
        let mut store = MemoryStore::default();
        // init で画像を入れる（版 2 になる）。&mut store は書き換える借り方、&split(..) は作った画像を借りる。expect("文") は、Err なら落とす（説明済み）。
        init(&mut store, "test", &split(RED, BLUE)).expect("init できる");
        // 最後の式。store を返す。
        store
    }

    fn split(left: [u8; 4], right: [u8; 4]) -> Image {
        // (0..HEIGHT) は 0 から HEIGHT の手前までの範囲。flat_map は、1 行ごとに並びを作り、全部を 1 本につなげる（説明済み）。
        let pixels = (0..HEIGHT)
            // |_| は、引数を使わないクロージャ。1 行ぶんの画素を (0..WIDTH) の x ごとに作る。if x < 12 { left } else { right } は、式として値になる if（左 12 列は left、残りは right）。
            .flat_map(|_| (0..WIDTH).map(|x| if x < 12 { left } else { right }))
            // flatten は、4 バイトの配列の並びを、バイトの 1 本の並びにほどく。
            .flatten()
            // collect は、集めて Vec にする（型は、下の Image::new の引数から決まる）。
            .collect();
        // Image::new は幅・高さ・画素列から画像を作る（Result を返す）。expect で開ける。
        Image::new(WIDTH, HEIGHT, pixels).expect("作れる")
    }

    // 赤と青の境目（x = 12）を、y = 10 で右へなでる。
    fn request() -> Smudge {
        // Smudge { 項目: 値, ... } で struct の値を作る。
        Smudge {
            expected_revision: None,
            // vec![ ... ] は、Vec を作るマクロ。(10.5, 10.5) の組が 1 点。
            points: vec![(10.5, 10.5), (45.5, 10.5)],
            region: None,
            strength: 0.9,
            width: 6.0,
        }
    }

    fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
        // 画素 (x, y) の最初のバイトの位置。as usize は、u32 を usize に変える型の変換（説明済み）。
        let at = ((y * WIDTH + x) * 4) as usize;
        // 4 つのバイトを順に読んで、配列 [u8; 4] にして返す。最後の式。
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    // &MemoryStore は、借りて読むだけ。戻り値の Vec<u8> は、いまの画像の画素列。
    fn current(store: &MemoryStore) -> Vec<u8> {
        // read_project().expect(..) で project.json を読み、.image で画像の参照を取り出す。
        let image = store.read_project().expect("読める").image;
        // store.blobs は blob を入れた表（BTreeMap）。get(&名前) は Option<&Vec<u8>>。expect で開けて、clone() で複製して返す。
        store.blobs.get(&image.blob).expect("blob がある").clone()
    }

    #[test]
    fn 引きのばすと新しい_blob_が書かれ_project_は版と通し番号が進む() {
        let mut store = stored();
        // 版などを、動かす前に控えておく。
        let before = store.read_project().expect("読める");

        // smudge を動かす。&mut store は書き換える借り方、&request() は、作った値をその場で借りる。
        let done = smudge(&mut store, &request()).expect("引きのばせる");

        let project = store.read_project().expect("読める");
        // assert_eq!(左, 右) は、等しくなければテストを落とす（説明済み）。版は 1 つ進む。
        assert_eq!(project.project_revision, before.project_revision + 1);
        assert_eq!(project.last_seq, before.last_seq + 1);
        assert_eq!(project.image.blob, done.blob);
        assert_eq!(done.project_revision, project.project_revision);
        // assert_ne! は、等しくないことを確かめる（説明済み）。新しい blob は、前と違う名前になる。
        assert_ne!(done.blob, before.image.blob);
        // &current(&store) は、いまの画素列を借りて、ハッシュを取る。ハッシュが blob の名前と同じ。
        assert_eq!(blake3_hex(&current(&store)), done.blob);
    }

    #[test]
    fn 色は右へ運ばれ筆の半径の外の画素は元のバイトのまま() {
        let mut store = stored();
        // 動かす前の画素列を控える。
        let before = current(&store);

        smudge(&mut store, &request()).expect("引きのばせる");

        let after = current(&store);
        // 赤が右へ運ばれて、青だった所が赤に寄る。
        // BLUE と比べる。[u8; 4] どうしの == は、4 バイトの全部が同じか。
        assert_ne!(pixel(&after, 30, 10), BLUE);
        // [3] は、配列の 4 つ目（透明度）。255 は不透明のまま。
        assert_eq!(pixel(&after, 30, 10)[3], 255);
        // 筆（直径 6、半径 3）の通り道の外は、1 画素も変わらない。
        // for (x, y) in [...] は、組の配列を 1 つずつ回して、2 つの名前に分ける（説明済み）。
        for (x, y) in [(30, 5), (30, 15), (0, 0), (59, 20), (50, 10), (5, 10)] {
            // assert_eq!(..., メッセージ) は、落ちたときにメッセージも出す（説明済み）。{x} は、変数をそのまま埋める。
            assert_eq!(pixel(&after, x, y), pixel(&before, x, y), "({x}, {y})");
        }
    }

    #[test]
    fn 一色の上では_blob_まで同じで版だけが進む() {
        // init で入れる画像は、左も右も同じ色（RED）。
        let mut store = MemoryStore::default();
        init(&mut store, "test", &split(RED, RED)).expect("init できる");
        let before = store.read_project().expect("読める");

        let done = smudge(&mut store, &request()).expect("引きのばせる");

        assert_eq!(done.blob, before.image.blob);
        assert_eq!(done.project_revision, before.project_revision + 1);
    }

    #[test]
    fn ログの行は元の点と太さと_strength_と結果の画像と通し番号を持つ() {
        let mut store = stored();
        let done = smudge(&mut store, &request()).expect("引きのばせる");

        assert_eq!(
            // store.lines は、書いたログの行の並び。last() は、最後の 1 つを Option<&LogLine> で返す（説明済み）。
            store.lines.last(),
            // Some(&値) は、「ある」の値を借りた形。last() の型に合わせる（説明済み）。ログの最後の行が、smudge の行になっている。
            Some(&LogLine::Smudge {
                image: ImageRef {
                    blob: done.blob,
                    height: HEIGHT,
                    width: WIDTH,
                },
                points: vec![(10.5, 10.5), (45.5, 10.5)],
                region: None,
                seq: 2,
                strength: 0.9,
                width: 6.0,
            })
        );
    }

    #[test]
    fn 結果の範囲は線を囲む四角に筆の半径を足して画像に切ったもの() {
        let mut store = stored();

        let done = smudge(&mut store, &request()).expect("引きのばせる");

        // x は 10〜45 に切り下がり、半径 3 を足して 7〜48（幅 42）。y は 10 ± 3 で 7〜13（高さ 7）。
        // bbox は Copy なので、このあとも done.preview を使える。
        let bbox = done.preview.bbox;
        // 組どうしを比べる。(x, y, 幅, 高さ) の順。
        assert_eq!((bbox.x, bbox.y, bbox.width, bbox.height), (7, 7, 42, 7));
        assert_eq!(done.preview.tiles, 1);
    }

    #[test]
    fn 不正な点と太さと_strength_は入力の誤りで何も書かない() {
        // 誤りの頼み方の配列。どれも、request() の 1 項目か 2 項目だけを変えた形。
        let bad = [
            // Smudge { points: ..., ..request() } は、points だけ変えて、残りは request() の値から引き継ぐ（説明済み）。以下の ..request() も同じ。
            Smudge {
                points: vec![(1.0, 1.0)],
                ..request()
            },
            Smudge {
                // vec![値; 個数] は、同じ値を個数だけ並べた Vec（説明済み）。点は 1,000 個までなので、1,001 個は断られる。
                points: vec![(1.0, 1.0); 1001],
                ..request()
            },
            Smudge {
                // 続けて同じ点が並ぶ（長さ 0 の線がある）。
                points: vec![(1.0, 1.0), (1.0, 1.0), (9.0, 9.0)],
                ..request()
            },
            Smudge {
                // 太さが 1 未満。
                width: 0.5,
                ..request()
            },
            Smudge {
                // 太さが 500 を超える。
                width: 501.0,
                ..request()
            },
            Smudge {
                // strength が 0 以下。
                strength: 0.0,
                ..request()
            },
            Smudge {
                // strength が 1 を超える。
                strength: 1.5,
                ..request()
            },
            Smudge {
                // f64::NAN は、数でない値（説明済み）。
                strength: f64::NAN,
                ..request()
            },
            // 太さ 500 で長い線は、計算の量が 2^30 を超える。
            Smudge {
                points: vec![(0.0, 5.0), (5000.0, 5.0)],
                width: 500.0,
                ..request()
            },
        ];

        // bad の要素を 1 つずつ取り出して回す。request は、上の関数 request() と同じ名前だが、ここでは変数（このブロックの中だけ）。
        for request in bad {
            let mut store = stored();
            // store.clone() で、書く前の保存先を複製して控える（MemoryStore は Clone）。
            let untouched = store.clone();

            // smudge の結果は Result<Filled, Error>。開けずに、そのまま受ける。
            let result = smudge(&mut store, &request);

            // matches!(値, 形) は、値がその形に合うかを bool にする（説明済み）。Err(Error::InvalidInput(_)) の _ は、中身は見ない。
            assert!(matches!(result, Err(Error::InvalidInput(_))));
            // 保存先が、複製した控えと同じ（何も書かれていない）こと。
            assert_eq!(store, untouched);
        }
    }

    #[test]
    fn 筆が画像に届かなければ入力の誤りで何も書かない() {
        let mut store = stored();
        let untouched = store.clone();
        // request() の点だけ変えた頼み方。画像（60×21）の外。同じ名前の変数 request が、関数 request() を隠すので、この後ろでは関数を呼べない。
        let request = Smudge {
            points: vec![(500.0, 500.0), (600.0, 500.0)],
            ..request()
        };

        let result = smudge(&mut store, &request);

        assert!(matches!(result, Err(Error::InvalidInput(_))));
        assert_eq!(store, untouched);
    }

    #[test]
    fn 期待する版が違えば競合で何も書かない() {
        let mut store = stored();
        let untouched = store.clone();
        // 期待する版を 99 にする（いまの版とは違う）。
        let request = Smudge {
            expected_revision: Some(99),
            ..request()
        };

        let result = smudge(&mut store, &request);

        // Error::Conflict は、版が合わない誤り（終了コード 4）。
        assert!(matches!(result, Err(Error::Conflict(_))));
        assert_eq!(store, untouched);
    }

    #[test]
    fn blob_の中身がハッシュと違えば何も書かない() {
        let mut store = stored();
        let name = store.read_project().expect("読める").image.blob;
        // get_mut は、書き換える借り方で 1 つ取り出す。[0] は最初のバイト。^= 1 は、最下位のビットを反転して入れ直す（説明済み）。ハッシュが合わなくなる。
        store.blobs.get_mut(&name).expect("blob がある")[0] ^= 1;
        let untouched = store.clone();

        let result = smudge(&mut store, &request());

        // Error::HashMismatch は、blob の中身がハッシュと違う誤り（終了コード 5）。
        assert!(matches!(result, Err(Error::HashMismatch(_))));
        assert_eq!(store, untouched);
    }

    #[test]
    fn プロジェクトが無ければ対象なし() {
        // 空の保存先（init していない）。
        let mut store = MemoryStore::default();

        let result = smudge(&mut store, &request());

        // Error::NotFound は、プロジェクトが無い誤り（終了コード 3）。
        assert!(matches!(result, Err(Error::NotFound(_))));
    }

    #[test]
    fn プレビューは_blob_を読まず何も書かずに本番と同じ_bbox_を返す() {
        let mut store = stored();
        // blob を消しても、プレビューは通る（読まない）。
        let name = store.read_project().expect("読める").image.blob;
        // remove(&名前) は、表から取り除いて、取り除いた値を Option で返す。あとで戻すために持っておく。
        let blob = store.blobs.remove(&name).expect("blob がある");
        let untouched = store.clone();

        // smudge_preview には、&store（読むだけの借り方）を渡す。blob が無くても通る。
        let preview = smudge_preview(&store, &request()).expect("返る");

        assert_eq!(store, untouched);
        // insert(名前, 中身) で blob を戻す。本番の smudge を動かすため。
        store.blobs.insert(name, blob);
        let done = smudge(&mut store, &request()).expect("引きのばせる");
        // dry-run の結果（bbox とタイルの数）が、本番の結果と同じ。RegionPreview は PartialEq と Debug を持つので assert_eq! で比べられる。
        assert_eq!(preview, done.preview);
    }

    #[test]
    fn プレビューも不正な頼み方と違う版と届かない筆は本番と同じ種類で断る() {
        // 読むだけなので、mut を付けない。
        let store = stored();
        let wrong_revision = Smudge {
            expected_revision: Some(99),
            ..request()
        };
        let outside = Smudge {
            points: vec![(500.0, 500.0), (600.0, 500.0)],
            ..request()
        };
        let heavy = Smudge {
            points: vec![(0.0, 5.0), (5000.0, 5.0)],
            width: 500.0,
            ..request()
        };
        let weak = Smudge {
            strength: 0.0,
            ..request()
        };

        assert!(matches!(
            smudge_preview(&store, &wrong_revision),
            Err(Error::Conflict(_))
        ));
        // for bad in [a, b, c] は、3 つの頼み方を 1 つずつ回す。入力の誤りは、どれも InvalidInput（終了コード 2）。
        for bad in [outside, heavy, weak] {
            assert!(matches!(
                smudge_preview(&store, &bad),
                Err(Error::InvalidInput(_))
            ));
        }
    }

    // 範囲 r1（x 14 から右、全部青）を足した保存先。
    fn stored_with_region() -> MemoryStore {
        let mut store = stored();
        let add = RegionAdd {
            expected_revision: None,
            feather: 0.0,
            polygon: vec![(14.0, 0.0), (60.0, 0.0), (60.0, 21.0), (14.0, 21.0)],
            smooth: false,
        };
        region_add(&mut store, &add).expect("範囲を足せる");
        store
    }

    fn in_r1() -> Smudge {
        Smudge {
            region: Some("r1".to_string()),
            ..request()
        }
    }

    #[test]
    fn 範囲を付けると範囲の外の赤は拾わず範囲の中は変わらない() {
        let mut plain = stored_with_region();
        let mut scoped = stored_with_region();
        let original = scoped.read_project().expect("ある").image.blob;

        let spread = smudge(&mut plain, &request()).expect("なでられる");
        let kept = smudge(&mut scoped, &in_r1()).expect("なでられる");

        // 範囲なしは、赤が青い側（範囲の中）へ伸びる。範囲ありは、範囲の外の赤を拾わないので、絵が 1 バイトも変わらず、blob の名前（画素のハッシュ）も元と同じ。
        assert_ne!(pixel(&plain.blobs[&spread.blob], 16, 10), BLUE);
        assert_eq!(kept.blob, original);
    }

    #[test]
    fn 範囲を付けたときのログの行は範囲の_id_を持ち版が進む() {
        let mut store = stored_with_region();
        let before = store.read_project().expect("ある").project_revision;

        let done = smudge(&mut store, &in_r1()).expect("なでられる");

        assert!(matches!(
            store.lines.last(),
            Some(LogLine::Smudge { region: Some(id), .. }) if id == "r1"
        ));
        assert_eq!(done.project_revision, before + 1);
    }

    #[test]
    fn 無い範囲は対象なしで筆が範囲に重ならなければ入力の誤り() {
        let mut store = stored_with_region();
        let lines = store.lines.len();
        let missing = Smudge {
            region: Some("r9".to_string()),
            ..request()
        };
        // 範囲は x 14 から右。筆は左端（x 0〜6）。
        let apart = Smudge {
            points: vec![(0.5, 10.5), (3.5, 10.5)],
            ..in_r1()
        };

        assert!(matches!(
            smudge(&mut store, &missing),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            smudge(&mut store, &apart),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            smudge_preview(&store, &apart),
            Err(Error::InvalidInput(_))
        ));
        assert_eq!(store.lines.len(), lines);
    }
}
