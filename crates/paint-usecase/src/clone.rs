// use は、他のファイルの名前を使えるようにする（説明済み）。Error は、usecase の誤りの種類の enum。
use crate::error::Error;
// { } で複数の名前をまとめて使う（説明済み）。Filled は結果の型、Target は「どの範囲か・期待する版」。apply_to_region は範囲に画素を重ねる共通の流れ、image_error は画像を作れなかったときの内部エラー、preview_in_project は読んだ project から dry-run の確かめをする関数。
use crate::fill::{Filled, Target, apply_to_region, image_error, preview_in_project};
// dry-run の結果（bbox とタイルの数）の型。
use crate::region::RegionPreview;
// ログの行の型と、保存の約束（読む・書く）。
use crate::store::{LogLine, ProjectReader, Store};
// paint-domain の clone.rs から。CloneError は誤りの種類、Flip は裏返しの向き、check_clone は引数の確かめ、clone_image は写して新しい画像を作る関数。
use paint_domain::clone::{CloneError, Flip, check_clone, clone_image};
// Point は (f64, f64) の組（座標）。
// MAX_COORD は、座標の上限の定数。エラーの文に値を埋め込むために取り込む（Point と同じ { } にまとめて書く）。
use paint_domain::region::{MAX_COORD, Point};

// clone の頼み方。source の点が dest の点に重なるように写す（rotate と flip の中心も dest）。rotate は度（−360〜360、画面で見て時計回りが正）。
// struct は、いくつかの値をまとめる型。pub は外からも使える（Gradient と同じ形の頼み方）。
pub struct CloneRequest {
    // dest は、写す先の点（f64 の組）。
    pub dest: Point,
    // Option<u64> は、あるか無いか。None なら、版を確かめない。
    pub expected_revision: Option<u64>,
    // flip は、裏返しの向き。
    pub flip: Flip,
    // region は、範囲の id（持ち主のある文字）。
    pub region: String,
    // rotate は度（小数）。
    pub rotate: f64,
    // source は、写す元の点。
    pub source: Point,
}

/// 範囲の窓に、絵の別の場所を回したり裏返したりして写して、新しい画像（blob）にする。保存の順番は `record` のとおり（blob → ログ → project.json）。範囲の外とぼかしの外の画素は、8bit で 1 つも変わらない。
/// # Errors
/// プロジェクトか blob か範囲が無いとき（3）、`expected_revision` が違うとき（4）、blob の中身がハッシュと違うとき（5）、source・dest・rotate が不正なとき、範囲を元の側に移した四角が画像と重ならないとき（2）、project.json が壊れているとき（1）、保存に失敗したとき。
// &mut (impl Store + ProjectReader) は、書く約束と読む約束の両方を満たす値を、書き換える借り方で受け取る（説明済み）。&CloneRequest は、借りて読むだけ。
pub fn clone_region(
    store: &mut (impl Store + ProjectReader),
    request: &CloneRequest,
) -> Result<Filled, Error> {
    // Target { ... } は、構造体の値を作る（gradient と同じ）。&request.region は、request の中の region を借りる。
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };

    // gradient と同じ共通の流れに、「写し方」と「ログの行の作り方」の 2 つのクロージャを渡す。最後の式なので、; なしで返す。
    apply_to_region(
        store,
        target,
        // 書く blob は、写した結果の 1 つだけ（説明済み）。
        None,
        // 画像と範囲のマスクを受け取って、写した新しい画像を返すクロージャ（説明済み）。外の request を借りて使える。
        |image, mask| {
            // clone_image は、窓を元の側へ写して、新しい画像を作る。引数の source・dest・rotate・flip は、request の中の値（どれも Copy なので、そのまま渡せる）。
            clone_image(
                image,
                mask,
                request.source,
                request.dest,
                request.rotate,
                request.flip,
            )
            // map_err は Err の中身だけ変える（説明済み）。clone_error は、下の関数。関数の名前をそのまま渡せる。
            .map_err(clone_error)
        },
        // 結果の画像の参照・範囲の id・通し番号を受け取って、ログの行を作るクロージャ。LogLine::Clone { ... } は、enum の形の値を作る。
        |image, region, seq| LogLine::Clone {
            // dest・flip・rotate・source は Copy なので、そのまま値で入る。
            dest: request.dest,
            flip: request.flip,
            // image・region・seq は、クロージャの引数をそのまま入れる省略形（説明済み）。
            image,
            region,
            rotate: request.rotate,
            seq,
            source: request.source,
        },
    )
}

/// 写したときの bbox（ぼかしを含む）と触れるタイルの数だけを返す。blob は読まず、何も書かない。
/// # Errors
/// `clone_region` と同じ（blob と書き込みの失敗を除く）。
// &impl ProjectReader は、読む約束だけを満たす値を借りる。書く約束は受け取らないので、何も書けない（説明済み）。
pub fn clone_preview(
    source: &impl ProjectReader,
    request: &CloneRequest,
) -> Result<RegionPreview, Error> {
    let target = Target {
        expected_revision: request.expected_revision,
        region: &request.region,
    };
    // read_project で project.json を読む。? は Err ならここで抜ける。
    let project = source.read_project()?;
    // 版と範囲を確かめて、bbox とタイルの数を返す（blob は読まない）。読んだ project を借りて渡す。
    let preview = preview_in_project(&project, target)?;

    // 本番と同じ確かめ。画像は作らない。窓は bbox（本番のマスクの値のある範囲と同じ）。
    // 本番と同じ確かめ（画像は作らない）。check_clone は Result<(), CloneError>。
    check_clone(
        // Some(値) は「ある」。窓として、bbox を渡す（Option の引数）。
        Some(preview.bbox),
        // 画像の幅と高さを、組（タプル）にして渡す。
        (project.image.width, project.image.height),
        request.source,
        request.dest,
        request.rotate,
        request.flip,
    )
    // Error に変えて、? で Err ならここで抜ける。成功の値 () は、使わずに捨てる。
    .map_err(clone_error)?;

    // Ok(値) は成功。最後の式なので、; なしで返す。
    Ok(preview)
}

/// `flip` の名前（`none`・`horizontal`・`vertical`）。ログと標準出力の JSON が使う。
#[must_use]
// #[must_use]（上の行）は、戻り値を捨てると警告する印。&'static str は、コードに書いた文字の借用（説明済み）。
pub fn flip_name(flip: Flip) -> &'static str {
    // match は形ごとに処理を分ける。Flip の形を全部書く（足りなければコンパイルできない）。
    match flip {
        Flip::Horizontal => "horizontal",
        Flip::None => "none",
        Flip::Vertical => "vertical",
    }
}

/// 名前（`none`・`horizontal`・`vertical`）から `flip` を作る。知らない名前は `None`。
#[must_use]
// Option<Flip> は、Flip があるか無いか。
pub fn parse_flip(name: &str) -> Option<Flip> {
    // 文字の値そのもので match する（説明済み）。
    match name {
        "horizontal" => Some(Flip::Horizontal),
        "none" => Some(Flip::None),
        "vertical" => Some(Flip::Vertical),
        // _ は「それ以外の全部」。知らない名前は None（説明済み）。
        _ => None,
    }
}

// 頼み方の誤りは入力の誤り（終了コード 2）。画像を作れなかったのは内部エラー。
// CloneError の形を全部書いて、usecase の Error に直す（gradient_error と同じ）。
fn clone_error(error: CloneError) -> Error {
    match error {
        // Image(inner) は、値を持つ形。中の値（inner）を取り出して、画像を作れなかった内部エラーにする。
        CloneError::Image(inner) => image_error(inner),
        // InvalidInput(文) は、入力の誤り（終了コード 2）。.to_string() は、借りた文から String を作る。NoOverlap は、元の側へ移した四角が画像と重ならない。
        CloneError::NoOverlap => Error::InvalidInput(
            "写す元が画像と重なりません（範囲を --source の側へ移した四角が、画像の外です）"
                .to_string(),
        ),
        // NotFinite は、有限でない数（NaN・無限大）。
        CloneError::NotFinite => Error::InvalidInput(
            "--source と --dest と --rotate は有限の数にしてください".to_string(),
        ),
        // OutOfRange は、座標の絶対値が上限を超えた。上限は region add と同じ。
        // format!("... {MAX_COORD} ...") は、定数 MAX_COORD の値を文に埋め込む（error.rs で説明済み）。文が長いので、format!( のあとで改行して、文を次の行に書く（rustfmt の形）。
        // 腕の終わりの )), は、format!( を閉じる ) と、Error::InvalidInput( を閉じる ) と、腕の区切りの , 。
        CloneError::OutOfRange => Error::InvalidInput(format!(
            "--source と --dest の座標は絶対値 {MAX_COORD} 以下にしてください"
        )),
        // RotateOutOfRange は、rotate が -360〜360 の外。腕の式を { } で包んでも、同じ意味。
        CloneError::RotateOutOfRange => {
            Error::InvalidInput("--rotate は -360 以上 360 以下にしてください".to_string())
        }
    }
}

#[cfg(test)]
// テストの mod（説明済み）。
mod tests {
    // super は、1 つ上（このファイル本体）。そこの名前を使う（説明済み）。
    use super::{CloneRequest, clone_preview, clone_region, flip_name, parse_flip};
    use crate::error::Error;
    // op.rs のテストの補助（偽の保存先 MemoryStore・範囲を足す操作・画像つきの保存先）を使う。
    use crate::op::tests::{MemoryStore, region_op, stored};
    // patch --from self と比べるために使う。
    use crate::patch::{PatchSelf, patch_self};
    // ログの行の型と、読む約束。
    use crate::store::{LogLine, ProjectReader};
    use paint_domain::clone::Flip;

    // 4×3 の画像に、範囲 r1（ぼかし 0.5 の四角）を足した保存先。
    // テストの補助。範囲 r1 を足した保存先を返す。
    fn with_region() -> MemoryStore {
        // mut は、あとで書き換える変数（説明済み）。
        let mut store = stored();
        // crate::op::run_op は、use せずに、道（パス）で書いた呼び出し。expect は、Err ならテストを失敗させる。
        crate::op::run_op(&mut store, &region_op(Some("r1"))).expect("範囲");
        store
    }

    // 窓を、左へ 1 画素の所から写す頼み方（回転も反転もなし。patch の offset (-1, 0) と同じ）。
    // テストの補助。clone の頼み方を作って返す。
    fn request() -> CloneRequest {
        // 最後の式なので、; なしで返す。
        CloneRequest {
            dest: (1.0, 0.0),
            expected_revision: None,
            // Flip::None は、反転しない形。
            flip: Flip::None,
            // "r1" は借りた文。to_string で、持ち主のある String にする。
            region: "r1".to_string(),
            rotate: 0.0,
            source: (0.0, 0.0),
        }
    }

    // 保存先の今の画像の画素（バイト列）を返す補助。
    fn pixels(store: &MemoryStore) -> Vec<u8> {
        // read_project は Result。expect で中身を出し、.image でその項目を取る。
        let image = store.read_project().expect("読める").image;
        // get は Option。expect で中身（&Vec<u8>）を出し、clone で持ち主のある Vec<u8> にして返す。
        store.blobs.get(&image.blob).expect("blob がある").clone()
    }

    #[test]
    // テスト名は日本語（検査の決まり）。
    fn 写すと画像は新しい_blob_になりログに_clone_の行が1つ増え版が上がる() {
        // 範囲 r1 のある保存先。
        let mut store = with_region();
        // 写す前の project を取っておく。
        let before = store.read_project().expect("読める");

        // clone_region は Result<Filled, Error>。expect で Filled を取り出す。
        let done = clone_region(&mut store, &request()).expect("写せる");

        // 写した後の project。
        let after = store.read_project().expect("読める");
        // assert_eq! は、2 つが等しいか確かめる。版が 1 つ上がる。
        assert_eq!(after.project_revision, before.project_revision + 1);
        assert_eq!(after.image.blob, done.blob);
        // assert_ne! は、等しくないことを確かめる。画像は新しい blob になる。
        assert_ne!(after.image.blob, before.image.blob);
        assert_eq!(
            // last() は、並びの最後の要素（Option<&LogLine>）。
            store.lines.last(),
            // Some(&値) は、「ある」の値を借りた形。最後のログの行が、clone の行になっている。
            Some(&LogLine::Clone {
                dest: (1.0, 0.0),
                flip: Flip::None,
                // image: after.image のように、項目に別の値を入れる（所有権が移る。after はこのあと使わない）。
                image: after.image,
                region: "r1".to_string(),
                rotate: 0.0,
                // seq は通し番号。写す前の最後の番号 + 1。
                seq: before.last_seq + 1,
                source: (0.0, 0.0),
            })
        );
    }

    #[test]
    // 回転も反転もなくて、差が整数なら、patch --from self と同じ絵になるか。
    fn 回転も反転もなく差が整数なら_patch_self_と同じ画像になる() {
        // clone で写す側と、patch で写す側を、同じ状態の保存先で作る。
        let mut by_clone = with_region();
        let mut by_patch = with_region();
        // PatchSelf { ... } は patch --from self の頼み方。offset (-1, 0) は、窓を左へ 1 画素の所から写す（request() の dest − source と同じ）。
        let copy = PatchSelf {
            expected_revision: None,
            offset: (-1, 0),
            region: "r1".to_string(),
        };

        // 戻り値は使わない（できた画像だけを比べる）。
        clone_region(&mut by_clone, &request()).expect("写せる");
        patch_self(&mut by_patch, &copy).expect("写せる");

        // 画素のバイト列どうしを比べる。
        assert_eq!(pixels(&by_clone), pixels(&by_patch));
        // ログの行の数も同じ。len() は、並びの長さ。
        assert_eq!(by_clone.lines.len(), by_patch.lines.len());
    }

    #[test]
    // 不正な頼み方は、入力の誤りで断られて、何も書かれないか。
    fn 不正な頼み方と画像の外を写す頼み方は入力の誤りで何も書かない() {
        let store = with_region();
        // [ ... ] は、配列。不正な頼み方を並べる。
        let bad = [
            CloneRequest {
                // ..request() は、残りの項目を request() の値から引き継ぐ書き方（説明済み）。rotate だけ変える。
                rotate: 361.0,
                ..request()
            },
            CloneRequest {
                // f64::NAN は「数でない値」（説明済み）。
                rotate: f64::NAN,
                ..request()
            },
            CloneRequest {
                // f64::INFINITY は、無限大。(x, y) の組で書く。
                source: (f64::INFINITY, 0.0),
                ..request()
            },
            CloneRequest {
                // dest の y だけが NaN。
                dest: (0.0, f64::NAN),
                ..request()
            },
            // 窓を元の側へ 100 画素ずらすと、画像の外になる。
            CloneRequest {
                source: (101.0, 0.0),
                ..request()
            },
        ];

        // 配列の要素を 1 つずつ取り出す。ここでは、変数 request が、関数 request() と同じ名前を使う（変数が優先される）。
        for request in bad {
            // clone で、保存先の複製を作る。複製に書かせて、元と比べる。
            let mut tried = store.clone();

            // Result のまま受け取る（expect しない）。
            let result = clone_region(&mut tried, &request);

            // matches!(値, 形) は、値がその形か（true か false）。_ は中の値を見ない。
            assert!(matches!(result, Err(Error::InvalidInput(_))));
            // 何も書かれていないので、複製は元と同じ。
            assert_eq!(tried, store);
        }
    }

    #[test]
    // 無い範囲は NotFound、違う版は Conflict になり、何も書かない。
    fn 知らない範囲は対象なし_違う版は競合で何も書かない() {
        let store = with_region();
        // 無い範囲 r9 を頼む。..request() で残りを引き継ぐ。
        let unknown = CloneRequest {
            region: "r9".to_string(),
            ..request()
        };
        // 違う版（99）を期待する頼み。Some(99) は「版 99 を期待する」。
        let wrong = CloneRequest {
            expected_revision: Some(99),
            ..request()
        };
        let mut tried = store.clone();

        // matches! の形が長いので、行を分けて書いてある。
        assert!(matches!(
            clone_region(&mut tried, &unknown),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            clone_region(&mut tried, &wrong),
            Err(Error::Conflict(_))
        ));
        assert_eq!(tried, store);
    }

    #[test]
    // dry-run のプレビューは、何も書かずに、本番と同じ bbox とタイルの数を返すか。
    fn プレビューは何も書かずに本番と同じ_bbox_とタイルの数を返す() {
        let store = with_region();
        // 本番で書く側の複製。
        let mut written = store.clone();

        // clone_preview は、読む約束だけを受け取る（&store を借りるだけ）。
        let preview = clone_preview(&store, &request()).expect("返る");
        let done = clone_region(&mut written, &request()).expect("写せる");

        // done.preview は、本番の結果の中のプレビュー。
        assert_eq!(preview, done.preview);
        // プレビューは何も書かないので、保存先は作ったときのまま。
        assert_eq!(store, with_region());
    }

    #[test]
    // プレビューも、本番と同じ誤りを断る。
    fn プレビューも本番と同じ誤りを断る() {
        let store = with_region();
        // rotate が範囲の外（-361）。
        let range = CloneRequest {
            rotate: -361.0,
            ..request()
        };
        // 元の側へ移した四角が、画像の外。
        let outside = CloneRequest {
            source: (101.0, 0.0),
            ..request()
        };
        let unknown = CloneRequest {
            region: "r9".to_string(),
            ..request()
        };
        let wrong = CloneRequest {
            expected_revision: Some(99),
            ..request()
        };

        assert!(matches!(
            clone_preview(&store, &range),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            clone_preview(&store, &outside),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            clone_preview(&store, &unknown),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            clone_preview(&store, &wrong),
            Err(Error::Conflict(_))
        ));
    }

    #[test]
    // 名前 → Flip → 名前 で、元に戻るか。
    fn 反転の名前は_none_horizontal_vertical_で行き来できる() {
        // 配列の 3 つの形を、1 つずつ取り出す。
        for flip in [Flip::None, Flip::Horizontal, Flip::Vertical] {
            // flip_name で名前にして、parse_flip で戻すと、Some(元の形) になる。
            assert_eq!(parse_flip(flip_name(flip)), Some(flip));
        }
        // 知らない名前は None。
        assert_eq!(parse_flip("both"), None);
        // 大文字は別の名前なので、None。
        assert_eq!(parse_flip("Horizontal"), None);
    }
}
