// Error は、usecase の誤りの種類の enum。
use crate::error::Error;
// Filled は fill と同じ結果の型。Target は「どの範囲か・期待する版」の頼み方。apply_to_region は、範囲に画素を重ねる共通の流れ。image_error は、画像を作れなかったときの内部エラー。preview_for_region は、dry-run の確かめ。
use crate::fill::{Filled, Target, apply_to_region, image_error, preview_for_region};
// dry-run の結果（bbox とタイルの数）の型。
use crate::region::RegionPreview;
// 保存の約束（Store・ProjectReader）と、ログの行の型。
use crate::store::{LogLine, ProjectReader, Store};
use paint_domain::fill::Rgba;
// GradientError は paint-domain の誤りの種類。check_gradient は引数の確かめ、gradient_image は塗って新しい画像を作る関数。
use paint_domain::gradient::{GradientError, Shape, check_gradient, gradient_image};
// MAX_COORD は、座標の上限の定数。エラーの文に値を埋め込むために取り込む（Point と同じ { } にまとめて書く）。
use paint_domain::region::{MAX_COORD, Point};

// gradient の頼み方。colors は start から end までに等間隔で並べる色（2〜16 色）、shape は色の位置の決め方。
// Fill や Stroke と同じ形の、頼み方の struct。pub は外からも使える。
pub struct Gradient {
    // Vec<Rgba> は色の並び。
    pub colors: Vec<Rgba>,
    // Point は (f64, f64) の組。end が終わり、start が始まりの座標。
    pub end: Point,
    // Option<u64> は、あるか無いか。None なら、版を確かめない。
    pub expected_revision: Option<u64>,
    pub region: String,
    pub shape: Shape,
    pub start: Point,
}

/// 範囲を、移り変わる色で塗って、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。範囲の外とぼかしの外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob か範囲が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、色の数・座標・向きが不正なとき（2）、project.json が壊れているとき（1）、保存に失敗したとき。
// fill と同じ受け取り方。&mut (impl Store + ProjectReader) は、書く約束と読む約束の両方を満たす値を、書き換える借り方で受け取る。&Gradient は借りて読むだけ。
pub fn gradient(
    store: &mut (impl Store + ProjectReader),
    request: &Gradient,
) -> Result<Filled, Error> {
    // Target { ... } は、構造体の値を作る。&request.region は、request の中の region を借りる。
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };

    // fill と同じ共通の流れに、「塗り方」と「ログの行の作り方」の 2 つのクロージャを渡す。最後の式なので、; なしで返す。
    apply_to_region(
        store,
        target,
        // 書く blob は、塗った結果の 1 つだけ。
        None,
        // 画像と範囲のマスクを受け取って、塗った新しい画像を返すクロージャ。外の request を借りて使える。
        |image, mask| {
            gradient_image(
                image,
                mask,
                // &request.colors は、Vec<Rgba> を &[Rgba] として借りる。
                &request.colors,
                request.shape,
                request.start,
                request.end,
            )
            // map_err は Err の中身だけ変える。gradient_error は、下の関数。関数の名前をそのまま渡せる。
            .map_err(gradient_error)
        },
        // 結果の画像の参照・範囲の id・通し番号を受け取って、ログの行を作るクロージャ。
        |image, region, seq| LogLine::Gradient {
            // request は借りているので、clone で持ち主のある Vec にする。
            colors: request.colors.clone(),
            // end・shape・start は Copy なので、そのまま値で入る。
            end: request.end,
            // image・region・seq は、クロージャの引数をそのまま入れる省略形。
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
// &impl ProjectReader は、読む約束だけを満たす値を借りる。書く約束は受け取らないので、何も書けない。
pub fn gradient_preview(
    source: &impl ProjectReader,
    request: &Gradient,
) -> Result<RegionPreview, Error> {
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };
    // 版と範囲を確かめて、bbox とタイルの数を返す（blob は読まない）。? は Err ならここで抜ける。
    let preview = preview_for_region(source, target)?;

    // 本番と同じ確かめ（色の数・座標・向き）。画像は作らない。
    // check_gradient は Result<(), GradientError>。map_err で Error に変え、? で Err なら抜ける。成功の値 () は、使わずに捨てる。
    check_gradient(&request.colors, request.start, request.end).map_err(gradient_error)?;

    // Ok(値) は成功。最後の式なので、; なしで返す。
    Ok(preview)
}

/// `shape` の名前（`linear` か `radial`）。ログと標準出力の JSON が使う。
// #[must_use] は、戻り値を使わずに捨てるとコンパイラが警告する印。&'static str は、コードに書いた文字の借用（説明済み）。
#[must_use]
pub fn shape_name(shape: Shape) -> &'static str {
    // match は形ごとに処理を分ける。Shape の形を全部書く（足りなければコンパイルできない）。
    match shape {
        Shape::Linear => "linear",
        Shape::Radial => "radial",
    }
}

/// 名前（`linear` か `radial`）から `shape` を作る。知らない名前は `None`。
#[must_use]
pub fn parse_shape(name: &str) -> Option<Shape> {
    // 文字の値そのもので match する。"linear" の腕は、name が "linear" のときに入る。
    match name {
        // Some(値) は「ある」。
        "linear" => Some(Shape::Linear),
        "radial" => Some(Shape::Radial),
        // _ は「それ以外の全部」。知らない名前は None。（文字の match は、全部の文字を書けないので _ が要る。形の enum の match には _ を書かない決まり。）
        _ => None,
    }
}

// 色の数・座標・向きの誤りは、頼み方の誤り（入力の誤り、終了コード 2）。画像を作れなかったのは内部エラー。
fn gradient_error(error: GradientError) -> Error {
    // GradientError の形を全部書いて、usecase の Error に直す。
    match error {
        // 色の数が範囲の外。InvalidInput(文) は、入力の誤り（終了コード 2）。
        GradientError::BadColorCount => {
            Error::InvalidInput("--colors は 2 色以上 16 色以下にしてください".to_string())
        }
        // Image(inner) は、値を持つ形。中の値（inner）を取り出して、画像を作れなかった内部エラーにする。
        GradientError::Image(inner) => image_error(inner),
        GradientError::NotFinite => {
            Error::InvalidInput("--start と --end は有限の数にしてください".to_string())
        }
        // OutOfRange は、座標の絶対値が上限を超えた。上限は region add と同じ。
        // format!("... {MAX_COORD} ...") は、定数 MAX_COORD の値を文に埋め込む（error.rs で説明済み）。文が長いので、format!( のあとで改行して、文を次の行に書く（rustfmt の形）。
        // 腕の終わりの )), は、format!( を閉じる ) と、Error::InvalidInput( を閉じる ) と、腕の区切りの , 。
        GradientError::OutOfRange => Error::InvalidInput(format!(
            "--start と --end の座標は絶対値 {MAX_COORD} 以下にしてください"
        )),
        GradientError::SamePoints => {
            Error::InvalidInput("--start と --end は違う点にしてください".to_string())
        }
    }
}

// #[cfg(test)] は、テストのときだけ組み込む印。mod tests { } は、テストをまとめる部品（説明済み）。
#[cfg(test)]
mod tests {
    // super は、1 つ上の部品（このファイルの本体）。その名前をテストで使えるようにする。
    use super::{Gradient, gradient, gradient_preview, parse_shape, shape_name};
    use crate::error::Error;
    use crate::fill::{Fill, fill};
    // op.rs のテスト用の部品（メモリ上の保存先・赤の色・範囲を足す操作・画像だけ入った保存先）を借りる。
    use crate::op::tests::{MemoryStore, RED, region_op, stored};
    use crate::region::{RegionAdd, region_add};
    use crate::store::{LogLine, ProjectReader};
    use paint_domain::gradient::Shape;

    // const は、変わらない値。[u8; 4] は u8 が 4 つの配列で、青（不透明）の色。
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    // 4×3 の画像の全体を覆う、ぼかし 0 の範囲 r1 を足した保存先。
    fn with_whole_region() -> MemoryStore {
        // let mut は、あとで書き換える変数。
        let mut store = stored();
        // 範囲を足す頼み方。polygon は、四角の 4 つの角（点の並び）。
        let add = RegionAdd {
            expected_revision: None,
            feather: 0.0,
            polygon: vec![(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)],
            smooth: false,
        };
        // &mut store は書き換える借り方。expect("文") は、Ok なら中身、Err なら文を出してテストを落とす。
        region_add(&mut store, &add).expect("範囲");
        // 最後の式（; なし）が戻り値。
        store
    }

    // 左端から右端へ、赤から青へ塗る頼み方。
    fn request() -> Gradient {
        Gradient {
            // vec![赤, 青] は 2 色の並び。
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
        // .image は project.json の画像の参照。
        let image = store.read_project().expect("読める").image;
        // blobs は名前から blob を探す表。get は Option、expect で取り出し、clone で持ち主のある Vec にして返す。
        store.blobs.get(&image.blob).expect("blob がある").clone()
    }

    // 画素の並び（R・G・B・A の 4 バイトずつ）の中の (x, y) の画素を返す。画像の幅は 4。
    fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
        // 1 画素は 4 バイト。行は 4 画素。at は、その画素の先頭のバイトの位置。
        let at = (y * 4 + x) * 4;
        // pixels[番号] は、その位置の 1 バイト。4 つを配列にして返す。
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }

    // #[test] は、テストの関数の印。名前は日本語（決まり）。
    #[test]
    fn 塗ると画像は新しい_blob_になりログに_gradient_の行が1つ増え版が上がる() {
        let mut store = with_whole_region();
        // 塗る前の project.json の中身を読んでおく。
        let before = store.read_project().expect("読める");

        let painted = gradient(&mut store, &request()).expect("塗れる");

        let after = store.read_project().expect("読める");
        // assert_eq!(左, 右) は、等しくなければテストを落とす。版も通し番号も 1 つだけ増える。
        assert_eq!(after.project_revision, before.project_revision + 1);
        assert_eq!(after.last_seq, before.last_seq + 1);
        // project.json の画像が、塗った結果の blob を指す。
        assert_eq!(after.image.blob, painted.blob);
        // assert_ne! は、等しくないことを確かめる。blob の名前は変わる。
        assert_ne!(after.image.blob, before.image.blob);
        // 範囲の一覧は変わらない。
        assert_eq!(after.regions, before.regions);
        // lines.last() は、ログの最後の行（Option）。Some(&値) と比べるので、& で借りた形にそろえる。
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

        // 戻り値は使わない。expect は成功を確かめるだけ。
        gradient(&mut store, &request()).expect("塗れる");

        let painted = pixels(&store);
        // 0..3 は 0, 1, 2 の範囲（終わりを含まない）。3 つの行を 1 つずつ見る。
        for y in 0..3 {
            // assert_eq! の 3 つ目の引数は、落ちたときに出す文。{y} は変数を埋める。
            assert_eq!(pixel(&painted, 0, y), RED, "左端 {y}");
            assert_eq!(pixel(&painted, 3, y), BLUE, "右端 {y}");
        }
        let middle = pixel(&painted, 1, 1);
        // assert!(条件, 文) は、条件が false なら落ちる。&& は「かつ」。赤と青の値が、0 と 255 の間にある（混ざっている）。{middle:?} は、デバッグの形で埋める。
        assert!(middle[0] > 0 && middle[0] < 255, "{middle:?}");
        assert!(middle[2] > 0 && middle[2] < 255, "{middle:?}");
    }

    #[test]
    fn 全部同じ色なら_fill_と同じ画像になる() {
        let mut by_gradient = with_whole_region();
        let mut by_fill = with_whole_region();
        // 4 つの数の配列が色。
        let color = [10, 200, 90, 128];

        // 配列を 1 つずつ取り出す。2 つの形（直線と円）を順に試す。
        for shape in [Shape::Linear, Shape::Radial] {
            let same = Gradient {
                // vec![値; 個数] は、同じ値を 3 つ並べた Vec。全部同じ色。
                colors: vec![color; 3],
                shape,
                // ..request() は、残りの項目を request() が返す値から引き継ぐ。
                ..request()
            };
            gradient(&mut by_gradient, &same).expect("塗れる");
            // 同じ色を、fill で塗る。Fill { ... } をその場で作って、借りて（&）渡す。
            fill(
                &mut by_fill,
                &Fill {
                    // color は、変数と同じ名前なので省略形。
                    color,
                    expected_revision: None,
                    region: "r1".to_string(),
                },
            )
            .expect("塗れる");

            // {shape:?} は、Shape をデバッグの形で埋める（Debug を持つ型だけ）。落ちたとき、どの形か分かる。
            assert_eq!(pixels(&by_gradient), pixels(&by_fill), "{shape:?}");
        }
    }

    #[test]
    fn 範囲とぼかしの外の画素は1バイトも変わらない() {
        // 全体を覆わない、ぼかし付きの範囲 r1 を足す（下の補助の関数）。
        let mut store = stored();
        region_add_r1(&mut store);
        let before = pixels(&store);

        let painted = gradient(&mut store, &request()).expect("塗れる");

        let after = pixels(&store);
        // 塗った結果の bbox（ぼかしを含む、変わりうる範囲）。
        let bbox = painted.preview.bbox;
        // 0..3_usize の _usize は、数の型を usize に決める書き方（説明済み）。二重の for で、全部の画素を見る。
        for y in 0..3_usize {
            for x in 0..4_usize {
                // as usize は、数を usize に変える。a..b は範囲（終わりを含まない）、contains(&x) は x が範囲に入るか。横も縦も入っていれば、bbox の中。
                let inside = (bbox.x as usize..(bbox.x + bbox.width) as usize).contains(&x)
                    && (bbox.y as usize..(bbox.y + bbox.height) as usize).contains(&y);
                // bbox の外の画素は、塗る前と同じ。
                if !inside {
                    assert_eq!(pixel(&after, x, y), pixel(&before, x, y), "({x}, {y})");
                }
            }
        }
        // 全体では、何かは変わっている（何も塗れていないテストにならないため）。
        assert_ne!(after, before);
    }

    // 4×3 の画像の中に収まる、ぼかし付きの範囲 r1。
    fn region_add_r1(store: &mut MemoryStore) {
        // crate:: は、このクレートの一番上からの道。run_op は、操作を 1 つ実行する。ここでは store が既に &mut なので、そのまま渡す。
        crate::op::run_op(store, &region_op(Some("r1"))).expect("範囲");
    }

    #[test]
    fn 色の数と座標と向きが不正なら入力の誤りで何も書かない() {
        let store = with_whole_region();
        // 誤りの頼み方の配列。どれも、request() の 1 項目だけを変えた形（..request() で残りを引き継ぐ）。
        let bad = [
            // 色が 1 色（少なすぎる）。
            Gradient {
                colors: vec![RED],
                ..request()
            },
            // 色が 17 色（多すぎる）。
            Gradient {
                colors: vec![RED; 17],
                ..request()
            },
            // 色が 0 色。Vec::new() は空の Vec。
            Gradient {
                colors: Vec::new(),
                ..request()
            },
            // start と end が同じ点。
            Gradient {
                end: (0.5, 1.5),
                ..request()
            },
            // f64::NAN は「数でない値」。有限ではない。
            Gradient {
                start: (f64::NAN, 1.5),
                ..request()
            },
            // f64::INFINITY は無限大。有限ではない。
            Gradient {
                end: (f64::INFINITY, 1.5),
                ..request()
            },
        ];

        // 配列を 1 つずつ取り出す。外の関数 request と同じ名前の変数 request が、この中では取り出した値を指す。
        for request in bad {
            // clone で、保存先の複製を作る。複製のほうで試し、元と比べる。
            let mut tried = store.clone();

            let result = gradient(&mut tried, &request);

            // matches!(値, 形) は、値がその形に合うか（bool）。Err(Error::InvalidInput(_)) の _ は、中身は見ない。
            assert!(matches!(result, Err(Error::InvalidInput(_))));
            // 何も書かれていない（保存先が元と同じ）。
            assert_eq!(tried, store);
        }
    }

    #[test]
    fn 色は2色から16色まで塗れる() {
        // 境目の 2 色と 16 色を試す。
        for count in [2, 16] {
            let mut store = with_whole_region();
            let many = Gradient {
                // vec![RED; count] は、同じ色を count 個並べる。
                colors: vec![RED; count],
                ..request()
            };

            // is_ok() は、Result が Ok のとき true。{count} は、落ちたときに出す文に埋める。
            assert!(gradient(&mut store, &many).is_ok(), "{count}");
        }
    }

    #[test]
    fn 知らない範囲は対象なし_違う版は競合で何も書かない() {
        let store = with_whole_region();
        // 無い範囲の id。
        let unknown = Gradient {
            region: "r9".to_string(),
            ..request()
        };
        // Some(99) は、期待する版を指定する（実際の版と違う）。
        let wrong = Gradient {
            expected_revision: Some(99),
            ..request()
        };

        let mut tried = store.clone();
        // NotFound は終了コード 3、Conflict は 4 になる誤り。matches! の使い方は上と同じ。
        assert!(matches!(
            gradient(&mut tried, &unknown),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            gradient(&mut tried, &wrong),
            Err(Error::Conflict(_))
        ));
        // 2 回とも失敗したので、何も書かれていない。
        assert_eq!(tried, store);
    }

    #[test]
    fn 期待する版が合えば塗れる() {
        let mut store = with_whole_region();
        // いまの版を読んで、それを期待する版にする。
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
        // プレビューは store を借りるだけ。本番は written の複製に書く。
        let mut written = store.clone();

        // gradient_preview は読む約束だけを受け取るので、&store（書き換えない借り方）で渡せる。
        let preview = gradient_preview(&store, &request()).expect("返る");
        let painted = gradient(&mut written, &request()).expect("塗れる");

        // bbox とタイルの数が、本番の結果と同じ。
        assert_eq!(preview, painted.preview);
        // store は、プレビューのあとも作ったときのまま（何も書かれていない）。
        assert_eq!(store, with_whole_region());
    }

    #[test]
    fn プレビューも不正な頼み方と知らない範囲と違う版を断る() {
        let store = with_whole_region();
        // 本番と同じ 4 つの誤りを、プレビューでも断ることを確かめる。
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
            // shape → 名前 → shape と戻して、元と同じ（Some で包んだ形と比べる）。
            assert_eq!(parse_shape(shape_name(shape)), Some(shape));
        }
        // 知らない名前と、大文字小文字が違う名前は None。
        assert_eq!(parse_shape("conic"), None);
        assert_eq!(parse_shape("Linear"), None);
    }
}
