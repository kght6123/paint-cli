// この部品は、操作を 1 つ受け取って、単独のコマンドと同じユースケースを呼ぶ。apply だけの別の計算は作らない。
// use は他のモジュールの名前を使えるようにする。crate:: は、このクレートの一番上からの場所。
use crate::checkpoint::{CheckpointRequest, checkpoint, planned};
// { } で 2 つまとめて使う（説明済み）。CloneRequest は clone の頼み方の型、clone_region は clone を実行する関数。
use crate::clone::{CloneRequest, clone_region};
use crate::error::Error;
use crate::export::verified_image;
use crate::fill::{Fill, fill};
use crate::filter::{Filter, FilterName, Scope, filter};
// Gradient は頼み方の型、gradient はその関数（fill や stroke と同じ組）。
use crate::gradient::{Gradient, gradient};
use crate::patch::{PatchExternal, PatchSelf, patch_external, patch_self};
use crate::region::{RegionAdd, region_add, region_id};
use crate::rollback::{RollbackRequest, rollback};
// Smudge は頼み方の型、smudge はその関数（stroke と同じ組。説明済み）。
use crate::smudge::{Smudge, smudge};
use crate::store::{ImageRef, ProjectReader, Store};
// Stroke は頼み方の型、stroke はその関数（fill と同じ組）。
use crate::stroke::{Stroke, stroke};
// Flip は、裏返しの向きの enum。
use paint_domain::clone::Flip;
use paint_domain::fill::Rgba;
// Shape は、gradient の色の位置の決め方。
use paint_domain::gradient::Shape;
use paint_domain::image::Image;
use paint_domain::patch::{MAX_EXTERNAL_BYTES, Place};
use paint_domain::region::{Bounds, Point};

// Op は、apply で実行できる 1 つの操作。enum の形ごとに、要る値（名前つきのフィールド）が違う。
// ログの op の行から seq と image を除いたものと同じ中身。Option<String> の id は、書かなくてもよい（書いたら採番と同じかを確かめる）。
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Checkpoint {
        id: Option<String>,
        name: Option<String>,
    },
    // rotate と flip は apply の入力では省ける（省くと 0 と none）。ログの行には常に書く。
    // Clone { ... } は、Op の 1 つの形（名前つきの値を持つ）。LogLine::Clone から、image と seq を除いた項目。形は名前順に並べる。
    // dest は写す先、source は元の点（どちらも Point）、rotate は度（f64）、flip は裏返しの向き。
    Clone {
        dest: Point,
        flip: Flip,
        region: String,
        rotate: f64,
        source: Point,
    },
    Fill {
        color: Rgba,
        region: String,
    },
    // shape は apply の入力では省ける（省くと linear）。ログの行には常に書く。
    // enum Op の新しい形。LogLine::Gradient と違い、image と seq は持たない（操作の頼み方だけ）。
    Filter {
        name: FilterName,
        scope: Scope,
        strength: u32,
    },
    Gradient {
        colors: Vec<Rgba>,
        end: Point,
        region: String,
        shape: Shape,
        start: Point,
    },
    PatchExternal {
        place: Place,
        region: String,
        source: ImageRef,
    },
    PatchSelf {
        offset: (i32, i32),
        region: String,
    },
    // smooth は apply の入力だけが持つ（省くと false）。ログの行には書かない（ログには、なめらかにした後の点を polygon に書く）。
    RegionAdd {
        feather: f64,
        id: Option<String>,
        polygon: Vec<Point>,
        // bool は true か false。RegionAdd の形が持つ値の 1 つ。
        smooth: bool,
    },
    Rollback {
        id: Option<String>,
        restored_from: String,
    },
    // Smudge { ... } は、値を持つ名前つきの形（Stroke と同じ）。points は筆が通る点、strength と width は小数。ログの行と違い、結果の画像（image）と通し番号は持たない。形は名前順に並べる。
    Smudge {
        points: Vec<Point>,
        // 範囲の id。省くと None（範囲を使わない）。
        region: Option<String>,
        strength: f64,
        width: f64,
    },
    Stroke {
        color: Rgba,
        feather: f64,
        points: Vec<Point>,
        region: Option<String>,
        widths: Vec<f64>,
    },
}

// impl 型 { } は、その型のメソッドを書く場所。
impl Op {
    // &'static str は、プログラムが動く間ずっとある文字の借用（コードに書いた文字列）。Self:: は、この型自身。
    // { .. } は「中のフィールドは見ない」という書き方。
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Checkpoint { .. } => "checkpoint",
            // { .. } は、中の値を見ない書き方（説明済み）。
            Self::Clone { .. } => "clone",
            Self::Fill { .. } => "fill",
            Self::Filter { .. } => "filter",
            // 新しい形の腕。{ .. } は中のフィールドを見ない（説明済み）。
            Self::Gradient { .. } => "gradient",
            Self::PatchExternal { .. } => "patch_external",
            Self::PatchSelf { .. } => "patch_self",
            Self::RegionAdd { .. } => "region_add",
            Self::Rollback { .. } => "rollback",
            // Smudge の腕を足した。match は全部の形を書かないとコンパイルできない（説明済み）。{ .. } は、中の項目を全部使わない書き方。
            Self::Smudge { .. } => "smudge",
            // Stroke の腕を足した。match は全部の形を書かないとコンパイルできないので、足さないと動かない。
            Self::Stroke { .. } => "stroke",
        }
    }
}

/// 1 つの操作を実行し、影響する範囲（bbox）と、採番した id（範囲かチェックポイントを作ったとき）を返す。
/// # Errors
/// そのコマンドが失敗するとき。指定した id が採番と違うとき（2）。
pub fn run_op(
    // &mut は書き換える借り方。impl A + B は「A と B の両方の約束を満たす型」なら何でも受け取る。
    store: &mut (impl Store + ProjectReader),
    op: &Op,
    // (A, B) は 2 つの値の組（タプル）。
) -> Result<(Bounds, Option<String>), Error> {
    // match は形ごとに処理を分ける。全部の形を書かないとコンパイルできない（_ => は禁止）。
    match op {
        // as_deref は Option<String> を Option<&str> にする（中身を借りるだけ）。clone は持ち主のある複製。
        Op::Checkpoint { id, name } => run_checkpoint(store, id.as_deref(), name.clone()),
        // Clone の形の中身を、名前のまま変数に取り出す。match が借りているので、dest などは参照（&）。
        Op::Clone {
            dest,
            flip,
            region,
            rotate,
            source,
            // 頼み方を作って呼ぶ部分は run_clone に分ける（Fill・Gradient と同じ形）。(*source, *dest) は、2 つの点を組（タプル）にして 1 つの引数にする。* は、借りた値の中身を取り出す（Point・f64・Flip は Copy）。region は借りたまま渡す。
        } => run_clone(store, region, (*source, *dest), *rotate, *flip),
        // 頼み方を作って呼ぶ部分は、run_op を短く保つために run_fill に分けた（gradient と同じ形）。*color は、借りている値（&Rgba）の中身を取り出す。
        Op::Fill { color, region } => run_fill(store, *color, region),
        Op::Filter {
            name,
            scope,
            strength,
        } => run_filter(store, *name, scope, *strength),
        // Gradient も、頼み方を作って呼ぶ部分は run_gradient に分ける。取り出した値は、match が借りているので参照。
        Op::Gradient {
            colors,
            end,
            region,
            shape,
            start,
            // colors と region は借りたまま渡す。end・shape・start は Copy なので、* で値を取り出す。
        } => run_gradient(store, colors, *end, region, *shape, *start),
        Op::PatchExternal {
            place,
            region,
            source,
            // 外部の画像は、先に blobs から読む必要があるので、別の関数に分ける。
        } => run_patch_external(store, *place, region.clone(), source),
        Op::PatchSelf { offset, region } => run_patch_self(store, *offset, region),
        Op::RegionAdd {
            feather,
            id,
            polygon,
            // パターンの中の名前は、取り出して変数にする。match が借りているので、smooth は &bool。
            smooth,
        } => {
            let request = RegionAdd {
                expected_revision: None,
                feather: *feather,
                polygon: polygon.clone(),
                // feather と同じ。* で &bool から bool にする。
                smooth: *smooth,
            };
            run_region_add(store, id.as_deref(), &request)
        }
        Op::Rollback { id, restored_from } => {
            run_rollback(store, id.as_deref(), restored_from.clone())
        }
        // Smudge の腕。points は借りた Vec<Point>、strength と width は借りた f64。{ points, strength, width } で、同じ名前の変数に取り出す（説明済み）。
        // strength と width は Copy なので、* で借りた先の値を取り出す（説明済み）。points は借りたまま渡す。run_op を短く保つために run_smudge に分けた（stroke と同じ形）。
        Op::Smudge {
            points,
            region,
            strength,
            width,
        } => run_smudge(store, points, region.as_deref(), *strength, *width),
        // 頼み方を作って呼ぶ部分は、run_op を短く保つために run_stroke に分けた（gradient と同じ形）。
        Op::Stroke {
            color,
            feather,
            points,
            region,
            widths,
        } => run_stroke(store, *color, *feather, points, region.as_deref(), widths),
    }
}

// run_op を短く保つために、patch_self の頼み方を作って呼ぶ部分を分けた（run_fill と同じ形）。
fn run_patch_self(
    store: &mut (impl Store + ProjectReader),
    offset: (i32, i32),
    region: &str,
) -> Result<(Bounds, Option<String>), Error> {
    let request = PatchSelf {
        expected_revision: None,
        offset,
        region: region.to_string(),
    };

    Ok((patch_self(store, &request)?.preview.bbox, None))
}

// Fill はコマンドの頼み方そのもの。版の確かめは apply の入口で済ませるので、expected_revision は None。
fn run_fill(
    // &mut (impl Store + ProjectReader) は、run_op と同じ（書き換える借り方で、2 つの約束を満たす型）。
    store: &mut (impl Store + ProjectReader),
    // Rgba は Copy の色。呼ぶ側が * で取り出した値を、借りずに受け取る。
    color: Rgba,
    // &str は、文字列を借りた参照。呼ぶ側の &String（region）は、そのまま &str として渡せる。
    region: &str,
    // 戻り値の型は run_op と同じ。(範囲, 採番した id か None) の組を Result で返す。
) -> Result<(Bounds, Option<String>), Error> {
    // Fill { 項目: 値, ... } で、頼み方の値を作る。color, は color: color の省略（説明済み）。
    let request = Fill {
        color,
        expected_revision: None,
        // to_string は、借りた文字から持ち主のある String を作る（Fill の region は String）。
        region: region.to_string(),
    };

    // ? は、Err ならその場で関数を抜けて返す。.preview.bbox は、返った値の中の中の値。
    Ok((fill(store, &request)?.preview.bbox, None))
}

// Fill と同じ作り。コマンドと同じ頼み方の値を作る。expected_revision の None は、版を確かめない（apply の入口で済ませる）。
// 引数は、run_op の match で取り出した値。color と feather は Copy の値、points と widths は借りた並び。
fn run_filter(
    store: &mut (impl Store + ProjectReader),
    name: FilterName,
    scope: &Scope,
    strength: u32,
) -> Result<(Bounds, Option<String>), Error> {
    let request = Filter {
        expected_revision: None,
        name,
        scope: scope.clone(),
        strength,
    };

    Ok((filter(store, &request)?.preview.bbox, None))
}

fn run_stroke(
    // &mut (impl A + B) は run_op と同じ。書き換える借り方で、Store と ProjectReader の両方を満たす値を受け取る。
    store: &mut (impl Store + ProjectReader),
    // Rgba は 4 つの数の色。Copy なので、借りずに値を受け取る（呼ぶ側で * で取り出した）。
    color: Rgba,
    // f64 は小数。
    feather: f64,
    // &[Point] は、Point の並びを借りたスライス。Vec<Point> を借りたものも、そのまま渡せる。
    points: &[Point],
    // Option<&str> は、範囲の id を借りたもの（無ければ None）。
    region: Option<&str>,
    // widths の &[f64] も同じ。
    widths: &[f64],
    // 戻り値は run_op と同じ。(Bounds, Option<String>) の組を Result で包む。
) -> Result<(Bounds, Option<String>), Error> {
    // Stroke { 名前: 値, ... } は、構造体の値を作る。名前と変数が同じなら、`color,` のように名前だけで書ける（フィールドの省略形）。
    let request = Stroke {
        // 変数 color の値を、同じ名前のフィールドに入れる省略形。
        color,
        // None は、版を確かめない（Option の「無い」）。
        expected_revision: None,
        // feather も省略形。
        feather,
        // 借りているだけなので、to_vec で持ち主のある Vec にする（widths も同じ）。
        points: points.to_vec(),
        region: region.map(str::to_string),
        // points と同じ。借りた並びから、新しい Vec を作る。
        widths: widths.to_vec(),
    };

    // fill と同じ。stroke(...)? の結果の preview.bbox を取り出し、(bbox, None) の組にして返す。None は、id を作らないという意味。
    Ok((stroke(store, &request)?.preview.bbox, None))
}

// smudge の頼み方を作って実行する。版の確かめは apply の入口で済ませるので、expected_revision は None。
// 引数の型は run_stroke と同じ作り（説明済み）。&[Point] は、点の並びを借りたスライス。
fn run_smudge(
    store: &mut (impl Store + ProjectReader),
    points: &[Point],
    region: Option<&str>,
    strength: f64,
    width: f64,
) -> Result<(Bounds, Option<String>), Error> {
    // Smudge { 項目: 値, ... } で頼み方を作る。None は、版を確かめない（Option の「無い」）。
    let request = Smudge {
        // None は、版を確かめない。
        expected_revision: None,
        // 借りているだけなので、to_vec で持ち主のある Vec にする（説明済み）。
        points: points.to_vec(),
        region: region.map(str::to_string),
        // strength と width は、変数と同じ名前のフィールドに入れる省略形（説明済み）。
        strength,
        width,
    };

    // stroke と同じ。smudge(...)? の結果の preview.bbox を取り出し、(bbox, None) の組にして返す。None は、id を作らないという意味。
    Ok((smudge(store, &request)?.preview.bbox, None))
}

// clone の頼み方を作って実行する。版の確かめは apply の入口で済ませるので、expected_revision は None。points は (source, dest)。
// 引数の型は run_fill と同じ作り（説明済み）。
fn run_clone(
    // run_fill と同じ（説明済み）。
    store: &mut (impl Store + ProjectReader),
    region: &str,
    // (Point, Point) は、点 2 つの組の型。.0 が source、.1 が dest。2 つの点を、1 つの引数にまとめて受け取る。
    points: (Point, Point),
    // 度。Copy の小数なので、借りずに値で受け取る。
    rotate: f64,
    // Flip も Copy なので、値で受け取る。
    flip: Flip,
) -> Result<(Bounds, Option<String>), Error> {
    // CloneRequest { ... } で、頼み方の値を作る（run_fill と同じ）。flip と rotate は、変数と同じ名前なので、名前だけの省略形（説明済み）。
    let request = CloneRequest {
        // points.1 は、組の 2 つ目（dest）。組の中身は .0、.1 の番号で取り出す。
        dest: points.1,
        expected_revision: None,
        flip,
        region: region.to_string(),
        rotate,
        // points.0 は、組の 1 つ目（source）。
        source: points.0,
    };

    // run_fill と同じ（? で Err なら抜け、.preview.bbox を取り出す）。clone は id を採番しないので、2 つ目は None。
    Ok((clone_region(store, &request)?.preview.bbox, None))
}

// gradient の頼み方を作って実行する。版の確かめは apply の入口で済ませるので、expected_revision は None。
// run_stroke と同じ作り。引数の借り方も同じ（store は書き換える借り方、colors は並びの借用、end・shape・start は Copy の値）。
fn run_gradient(
    store: &mut (impl Store + ProjectReader),
    colors: &[Rgba],
    end: Point,
    // &str は借りた文字。
    region: &str,
    shape: Shape,
    start: Point,
) -> Result<(Bounds, Option<String>), Error> {
    // 構造体の値を作る。end・shape・start は、変数と名前が同じなので省略形（run_stroke で説明済み）。
    let request = Gradient {
        // to_vec は、借りた並びから持ち主のある Vec を作る（説明済み）。
        colors: colors.to_vec(),
        end,
        expected_revision: None,
        // to_string は、借りた文字から持ち主のある String を作る。
        region: region.to_string(),
        shape,
        start,
    };

    // stroke と同じ。gradient(...)? の結果の preview.bbox を取り出し、(bbox, None) の組にして返す。
    Ok((gradient(store, &request)?.preview.bbox, None))
}

// checkpoint と rollback は、次の id と、影響する範囲（画像の全体）を planned で先に求める。
fn run_checkpoint(
    store: &mut (impl Store + ProjectReader),
    id: Option<&str>,
    name: Option<String>,
) -> Result<(Bounds, Option<String>), Error> {
    let next = planned(&store.read_project()?)?;
    let request = CheckpointRequest {
        expected_revision: None,
        name,
    };
    // 書く前に、指定された id が次の番号と同じかを確かめる。
    ensure_id(id, &next.id)?;

    // .map(|x| ...) は、Ok の中身だけを変えるクロージャ（無名の関数）を当てる。Err はそのまま返る。
    checkpoint(store, &request).map(|saved| (next.preview.bbox, Some(saved.id)))
}

// rollback の版。戻し先の確かめ（blob のハッシュ）は、ユースケースの中で行う。
fn run_rollback(
    store: &mut (impl Store + ProjectReader),
    id: Option<&str>,
    restored_from: String,
) -> Result<(Bounds, Option<String>), Error> {
    let next = planned(&store.read_project()?)?;
    let request = RollbackRequest {
        checkpoint: restored_from,
        expected_revision: None,
    };
    ensure_id(id, &next.id)?;

    rollback(store, &request).map(|saved| (next.preview.bbox, Some(saved.id)))
}

// 範囲の id は、project.json の next_region から決まる。
fn run_region_add(
    store: &mut (impl Store + ProjectReader),
    id: Option<&str>,
    request: &RegionAdd,
) -> Result<(Bounds, Option<String>), Error> {
    let next = region_id(store.read_project()?.next_region);
    ensure_id(id, &next)?;

    region_add(store, request).map(|added| (added.preview.bbox, Some(added.region_id)))
}

// 外部の画像を blobs から読んで、patch --from external と同じユースケースに渡す。
fn run_patch_external(
    store: &mut (impl Store + ProjectReader),
    place: Place,
    region: String,
    source: &ImageRef,
) -> Result<(Bounds, Option<String>), Error> {
    // |hash, len| { ... } は、引数を 2 つ受け取るクロージャ。load_image が、読み方としてこれを呼ぶ。
    // このクロージャは store を読むだけの借り方なので、呼び終わった下で store を書き換えられる。
    let external = load_image(source, MAX_EXTERNAL_BYTES, |hash, len| {
        store.read_blob(hash, len)
    })?;
    let request = PatchExternal {
        expected_revision: None,
        // & は借用。画像を持ち主のまま貸す。
        external: &external,
        place,
        region,
    };

    Ok((patch_external(store, &request)?.preview.bbox, None))
}

// Result<(), Error> の () は「値なし」。確かめるだけの関数。
fn ensure_id(given: Option<&str>, assigned: &str) -> Result<(), Error> {
    // if let 形 = 値 && 条件 は、形が合って、条件も満たすときだけ入る（let チェーン）。
    if let Some(given) = given
        && given != assigned
    {
        return Err(Error::InvalidInput(format!(
            "id が採番と違います（指定 {given}、次の番号は {assigned}）。id を省くか、合わせてください"
        )));
    }

    Ok(())
}

// pub(crate) は、このクレートの中だけに見せる。画像の参照（blob の名前と大きさ）を確かめながら読む。
// 読み方は引数で受け取るので、.paint/blobs からも --blobs の場所からも同じ確かめで読める。
pub(crate) fn load_image(
    reference: &ImageRef,
    limit: usize,
    // impl FnOnce(引数) -> 戻り値 は、1 回だけ呼ぶ関数やクロージャを受け取る書き方。
    read: impl FnOnce(&str, usize) -> Result<Vec<u8>, Error>,
) -> Result<Image, Error> {
    // blob の名前は BLAKE3 の 16 進 64 桁だけ。ほかの文字を通すと、フォルダの外を指せてしまう。
    // bytes().all(..) は、全部のバイトが条件を満たすか。matches! は値が形に合うかで、b'0'..=b'9' はバイトの範囲。
    let is_hash = reference.blob.len() == 64
        && reference
            .blob
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    if !is_hash {
        return Err(Error::InvalidInput(
            "画像の blob は、16 進の小文字 64 桁で指定してください".to_string(),
        ));
    }
    // 読む前に大きさを確かめる（大きすぎる画像のために、メモリを確保しない）。
    let len = Image::byte_len(reference.width, reference.height)?;
    if len > limit {
        return Err(Error::InvalidInput(format!(
            "画像が大きすぎます（{len} バイト、上限 {limit} バイト）"
        )));
    }
    let pixels = read(&reference.blob, len)?;

    // ハッシュが合うことを確かめてから、画像にする（合わなければ終了コード 5）。
    verified_image(reference, pixels)
}

#[cfg(test)]
// pub(crate) mod にして、偽物の保存先などを apply のテストでも使う。
pub(crate) mod tests {
    use super::{Op, run_op};
    use crate::checkpoint::{CheckpointRequest, checkpoint};
    // テストで、clone の頼み方の型と、ユースケースを直接呼ぶ関数を使う。
    use crate::clone::{CloneRequest, clone_region};
    use crate::error::Error;
    use crate::fill::{Fill, fill};
    // テストでも、gradient の頼み方の型と関数を使う。
    use crate::gradient::{Gradient, gradient};
    use crate::init::init;
    use crate::patch::{PatchExternal, PatchSelf, patch_external, patch_self};
    use crate::region::{RegionAdd, region_add};
    use crate::rollback::{RollbackRequest, rollback};
    // テストで、コマンドと同じ頼み方を直接作って比べる。
    use crate::smudge::{Smudge, smudge};
    use crate::store::{ImageRef, LogLine, Project, ProjectReader, Store};
    // テストで、コマンドと同じ頼み方を直接作って比べる。
    use crate::stroke::{Stroke, stroke};
    // テストで使う Flip。
    use paint_domain::clone::Flip;
    // テストで Shape::Radial を使う。
    use paint_domain::gradient::Shape;
    use paint_domain::hash::blake3_hex;
    use paint_domain::image::Image;
    use paint_domain::patch::Place;
    use std::collections::BTreeMap;

    const POLYGON: [(f64, f64); 4] = [(0.5, 0.5), (3.5, 0.5), (3.5, 2.5), (0.5, 2.5)];
    pub(crate) const RED: [u8; 4] = [255, 0, 0, 255];
    const PLACE: Place = Place {
        h: 2,
        w: 2,
        x: 1,
        y: 0,
    };

    #[derive(Clone, Default, PartialEq, Debug)]
    // MemoryStore は、ファイルの代わりにメモリに持つ偽物の保存先。
    pub(crate) struct MemoryStore {
        pub(crate) blobs: BTreeMap<String, Vec<u8>>,
        pub(crate) lines: Vec<LogLine>,
        project: Option<Project>,
    }

    impl ProjectReader for MemoryStore {
        fn read_blob(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error> {
            let pixels = self
                .blobs
                .get(hash)
                .ok_or_else(|| Error::NotFound("blob".to_string()))?;
            assert_eq!(pixels.len(), expected_len);
            Ok(pixels.clone())
        }

        fn read_project(&self) -> Result<Project, Error> {
            self.project
                .clone()
                .ok_or_else(|| Error::NotFound("project.json".to_string()))
        }
    }

    impl Store for MemoryStore {
        fn discard_unconfirmed(&mut self, _last_seq: u64) -> Result<(), Error> {
            Ok(())
        }

        fn append_log(&mut self, line: &LogLine) -> Result<(), Error> {
            self.lines.push(line.clone());
            Ok(())
        }

        fn commit(&mut self) -> Result<(), Error> {
            Ok(())
        }

        fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error> {
            self.blobs.insert(hash.to_string(), pixels.to_vec());
            Ok(())
        }

        fn write_project(&mut self, project: &Project) -> Result<(), Error> {
            self.project = Some(project.clone());
            Ok(())
        }
    }

    fn source() -> Image {
        Image::new(2, 2, [0, 255, 0, 255].repeat(4)).expect("作れる")
    }

    fn source_ref() -> ImageRef {
        ImageRef {
            blob: blake3_hex(source().pixels()),
            height: 2,
            width: 2,
        }
    }

    // 4×3 の画像で init した保存先。外部の画像の blob も入れておく。
    pub(crate) fn stored() -> MemoryStore {
        let mut store = MemoryStore::default();
        // (0..48).collect() は、0 から 47 までの数を順に並べた Vec を作る。
        let pixels = (0..48).collect();
        let image = Image::new(4, 3, pixels).expect("作れる");
        init(&mut store, "test", &image).expect("init できる");
        store
            .put_blob(&source_ref().blob, source().pixels())
            .expect("入る");
        store
    }

    pub(crate) fn region_op(id: Option<&str>) -> Op {
        Op::RegionAdd {
            feather: 0.5,
            id: id.map(str::to_string),
            polygon: POLYGON.to_vec(),
            // 新しい項目。今までのテストは smooth しない。
            smooth: false,
        }
    }

    // 4×3 の画像の真ん中の行を、太さ 2 の半透明の赤で引く線。
    // pub(crate) は、このクレートの中だけ公開（apply・replay のテストも使う）。
    pub(crate) fn stroke_op() -> Op {
        Op::Stroke {
            // 色は [R, G, B, A] の配列（A が透明度）。点は (x, y) の組の Vec、太さは数の Vec。
            color: [255, 0, 0, 128],
            feather: 0.5,
            points: vec![(0.5, 1.5), (3.5, 1.5)],
            region: None,
            widths: vec![2.0],
        }
    }

    // 4×3 の画像の真ん中の行を、左から右へ筆の太さ 3 でなでる smudge。
    // pub(crate) は、このクレートの中だけ公開（apply・replay のテストも使う）。
    // 戻り値は Op。テストが何度も同じ操作を作るので、関数にした。
    pub(crate) fn smudge_op() -> Op {
        // Op::Smudge { ... } は、smudge の操作の値。
        Op::Smudge {
            // vec![...] で点の Vec を作る。(0.5, 1.5) の組が 1 点。画像の真ん中の行（y = 1.5）を、左（0.5）から右（3.5）へ。
            points: vec![(0.5, 1.5), (3.5, 1.5)],
            region: None,
            strength: 0.7,
            width: 3.0,
        }
    }

    // 範囲 r1 を、赤から青へ左から右へ塗る gradient（範囲 r1 を先に足しておく）。
    // pub(crate) は、同じクレートの中だけに見せる（説明済み）。apply と replay のテストが使う。
    pub(crate) fn gradient_op() -> Op {
        // 最後の式なので、; を付けずに Op を返す。色は赤（不透明）から青（半透明）へ。
        Op::Gradient {
            colors: vec![[255, 0, 0, 255], [0, 0, 255, 128]],
            // 座標は小数の組。x は 0.5 から 3.5、y は 1.5 のまま。
            end: (3.5, 1.5),
            region: "r1".to_string(),
            shape: Shape::Radial,
            start: (0.5, 1.5),
        }
    }

    // 範囲 r1 の窓へ、(3, 1) の点を (2, 1) の点に重ねて、左右に裏返してから時計回りに 90 度回して写す clone（範囲 r1 を先に足しておく）。
    // pub(crate) は、同じクレートの中だけに見せる（説明済み）。apply と replay のテストが使う。
    pub(crate) fn clone_op() -> Op {
        // 最後の式なので、; を付けずに Op を返す（gradient_op と同じ）。
        Op::Clone {
            dest: (2.0, 1.0),
            // Flip::Horizontal は、enum の形を :: で指す書き方。
            flip: Flip::Horizontal,
            region: "r1".to_string(),
            rotate: 90.0,
            source: (3.0, 1.0),
        }
    }

    // すべての種類の操作を 1 回以上使う並び。
    pub(crate) fn all_ops() -> Vec<Op> {
        vec![
            region_op(Some("r1")),
            Op::Checkpoint {
                id: Some("cp-0001".to_string()),
                name: Some("前".to_string()),
            },
            Op::Fill {
                color: RED,
                region: "r1".to_string(),
            },
            Op::PatchSelf {
                offset: (1, 0),
                region: "r1".to_string(),
            },
            Op::PatchExternal {
                place: PLACE,
                region: "r1".to_string(),
                source: source_ref(),
            },
            region_op(None),
            Op::Rollback {
                id: Some("cp-0002".to_string()),
                restored_from: "cp-0001".to_string(),
            },
            region_op(Some("r3")),
        ]
    }

    // all_ops と同じことを、コマンドのユースケースを 1 つずつ呼んで行う。
    fn run_commands(store: &mut MemoryStore) {
        let add = RegionAdd {
            expected_revision: None,
            feather: 0.5,
            polygon: POLYGON.to_vec(),
            // 同じ。
            smooth: false,
        };
        let mark = CheckpointRequest {
            expected_revision: None,
            name: Some("前".to_string()),
        };
        let paint = Fill {
            color: RED,
            expected_revision: None,
            region: "r1".to_string(),
        };
        let copy = PatchSelf {
            expected_revision: None,
            offset: (1, 0),
            region: "r1".to_string(),
        };
        let external = source();
        let paste = PatchExternal {
            expected_revision: None,
            external: &external,
            place: PLACE,
            region: "r1".to_string(),
        };
        let back = RollbackRequest {
            checkpoint: "cp-0001".to_string(),
            expected_revision: None,
        };

        region_add(store, &add).expect("範囲");
        checkpoint(store, &mark).expect("チェックポイント");
        fill(store, &paint).expect("塗る");
        patch_self(store, &copy).expect("写す");
        patch_external(store, &paste).expect("貼る");
        region_add(store, &add).expect("範囲");
        rollback(store, &back).expect("戻す");
        region_add(store, &add).expect("範囲");
    }

    #[test]
    // 保存先の中身（blob・ログ・project.json）が丸ごと同じになることを確かめる。
    fn 操作を順に実行した結果は_コマンドを順に実行した結果と同じになる() {
        let mut by_op = stored();
        let mut by_command = stored();

        let ids: Vec<Option<String>> = all_ops()
            .iter()
            .map(|op| run_op(&mut by_op, op).expect("実行できる").1)
            .collect();
        run_commands(&mut by_command);

        assert_eq!(by_op, by_command);
        assert_eq!(ids[6].as_deref(), Some("cp-0002"));
        assert_eq!(ids[7].as_deref(), Some("r3"));
    }

    #[test]
    // 同じ頼みを、操作（run_op）と、ユースケースを直接呼ぶのとで 1 回ずつ実行して、結果を比べる。
    fn stroke_の操作は_コマンドと同じ結果になり名前は_stroke() {
        // mut は、あとで書き換える変数。同じ状態の保存先を 2 つ作る。
        let mut by_op = stored();
        let mut by_command = stored();
        let request = Stroke {
            color: [255, 0, 0, 128],
            expected_revision: None,
            feather: 0.5,
            points: vec![(0.5, 1.5), (3.5, 1.5)],
            region: None,
            widths: vec![2.0],
        };

        // 戻り値の組 (bbox, id) を 2 つの変数に分ける。expect は、Err ならメッセージを付けてテストを失敗させる。
        let (bbox, id) = run_op(&mut by_op, &stroke_op()).expect("実行できる");
        // 戻り値は使わない（書かれた結果だけを比べる）。
        stroke(&mut by_command, &request).expect("引ける");

        // 保存先どうしの比べ（中の project・ログ・blob が全部同じか）。
        assert_eq!(by_op, by_command);
        assert_eq!(id, None);
        // 組どうしを比べる。画像（4×3）の全体に届く。
        assert_eq!((bbox.x, bbox.y, bbox.width, bbox.height), (0, 0, 4, 3));
        assert_eq!(stroke_op().name(), "stroke");
    }

    #[test]
    fn smudge_の操作は_コマンドと同じ結果になり名前は_smudge() {
        // run_op で動かす側と、コマンドと同じ頼み方で直接 smudge を動かす側の、2 つの保存先。
        let mut by_op = stored();
        let mut by_command = stored();
        // コマンドと同じ頼み方（Smudge）を直接作る。値は smudge_op() と同じ。
        let request = Smudge {
            expected_revision: None,
            points: vec![(0.5, 1.5), (3.5, 1.5)],
            region: None,
            strength: 0.7,
            width: 3.0,
        };

        // run_op は (bbox, id) の組を返す。let (a, b) = ... で、組を 2 つの名前に分ける（説明済み）。&mut by_op は書き換える借り方、&smudge_op() は作った値をその場で借りる。
        let (bbox, id) = run_op(&mut by_op, &smudge_op()).expect("実行できる");
        // 同じ頼み方を、smudge で直接動かす。結果の Filled は使わない。
        smudge(&mut by_command, &request).expect("引きのばせる");

        // 保存先どうしが同じ（blob・ログ・project.json が同じ）。MemoryStore は PartialEq を持つ（derive。説明済み）。
        assert_eq!(by_op, by_command);
        // id は None（smudge は id を作らない）。Option どうしの比べ。
        assert_eq!(id, None);
        // bbox の (x, y, 幅, 高さ) を組にして、4×3 の画像の全体（0, 0, 4, 3）と比べる。筆の半径 1 を足すと、画像の端で切れる。
        assert_eq!((bbox.x, bbox.y, bbox.width, bbox.height), (0, 0, 4, 3));
        // name() は、Op の名前（&'static str）を返す（説明済み）。
        assert_eq!(smudge_op().name(), "smudge");
    }

    #[test]
    // smooth の操作は、コマンドの頼み方（smooth: true）と同じ結果になり、ログには割った後の点が入る。
    fn region_add_の_smooth_の操作は_コマンドと同じ結果になる() {
        // stored() は、テストの保存の偽物を作る補助。2 つ作り、片方は op で、片方はコマンドで動かして比べる。
        let mut by_op = stored();
        let mut by_command = stored();
        // vec![...] は Vec を作る。(f64, f64) の組が 1 つの点。
        let polygon = vec![(0.5, 0.5), (3.5, 0.5), (3.0, 2.5), (1.0, 2.5)];
        // Op::RegionAdd { ... } は、enum の形を値として作る式。
        let op = Op::RegionAdd {
            feather: 0.0,
            id: Some("r1".to_string()),
            // clone は複製。あとでも polygon を使うので、持ち主ごと渡さず、複製を渡す。
            polygon: polygon.clone(),
            smooth: true,
        };
        // こちらは、コマンドの頼み方（構造体）。
        let request = RegionAdd {
            expected_revision: None,
            feather: 0.0,
            polygon: polygon.clone(),
            smooth: true,
        };

        // (_, id) は、戻り値の組を分ける。最初の値は使わない（_）。&mut は書き換える借り方。
        let (_, id) = run_op(&mut by_op, &op).expect("実行できる");
        // 戻り値の中身は使わないので、変数に入れない。
        region_add(&mut by_command, &request).expect("足せる");

        // 保存の偽物どうしを、中身が全部同じか == で比べる。
        assert_eq!(by_op, by_command);
        // as_deref は、Option<String> を Option<&str> にして、Some("r1") と比べられるようにする。
        assert_eq!(id.as_deref(), Some("r1"));
        // 保存した範囲は、割った後の点（元の点より多い）。
        // read_project は Result。expect で取り出し、.regions で範囲の Vec を取る。
        let saved = by_op.read_project().expect("ある").regions;
        // saved[0] は最初の範囲。len は点の数。
        assert!(saved[0].polygon.len() > polygon.len());
    }

    // 操作として実行した結果が、コマンドと同じ頼み方で直接呼んだ結果と同じになることを確かめる。
    #[test]
    fn gradient_の操作は_コマンドと同じ結果になり名前は_gradient() {
        // let mut は、あとで書き換える変数。stored() は、画像だけ入っているメモリ上の保存先を作る補助の関数。
        let mut by_op = stored();
        let mut by_command = stored();
        // 範囲を足す頼み方。POLYGON.to_vec() は、定数の並びから Vec を作る。
        let add = RegionAdd {
            expected_revision: None,
            feather: 0.5,
            polygon: POLYGON.to_vec(),
            smooth: false,
        };
        // gradient の頼み方を直接作る。gradient_op() と同じ値。
        let request = Gradient {
            colors: vec![[255, 0, 0, 255], [0, 0, 255, 128]],
            end: (3.5, 1.5),
            expected_revision: None,
            region: "r1".to_string(),
            shape: Shape::Radial,
            start: (0.5, 1.5),
        };

        // expect("文") は、Ok ならその中身、Err ならその文を出してテストを落とす。&mut は書き換える借り方。
        run_op(&mut by_op, &region_op(Some("r1"))).expect("実行できる");
        // let (a, b) = 式; は、組を 2 つの変数に分けて受け取る。
        let (bbox, id) = run_op(&mut by_op, &gradient_op()).expect("実行できる");
        // 同じことを、コマンドと同じ関数を直接呼んで行う。
        region_add(&mut by_command, &add).expect("範囲");
        gradient(&mut by_command, &request).expect("塗れる");

        // 保存先の中身（画像・ログ・project.json）が全部同じ。
        assert_eq!(by_op, by_command);
        // id は、gradient は作らないので None。
        assert_eq!(id, None);
        // bbox の 4 つの値を組にして、期待する組と比べる。
        assert_eq!((bbox.x, bbox.y, bbox.width, bbox.height), (0, 0, 4, 3));
        // 名前は、ログや apply の結果に出る。
        assert_eq!(gradient_op().name(), "gradient");
    }

    #[test]
    fn clone_の操作は_コマンドと同じ結果になり名前は_clone() {
        let mut by_op = stored();
        let mut by_command = stored();
        // コマンド（ユースケース）と同じ頼み方。clone_op と同じ値。
        let request = CloneRequest {
            dest: (2.0, 1.0),
            expected_revision: None,
            flip: Flip::Horizontal,
            region: "r1".to_string(),
            rotate: 90.0,
            source: (3.0, 1.0),
        };

        // 範囲 r1 を足す。clone の前に、範囲が要る。expect は、Err ならテストを失敗させる（説明済み）。
        run_op(&mut by_op, &region_op(Some("r1"))).expect("実行できる");
        // 戻り値の組 (bbox, id) を 2 つの変数に分ける（stroke と同じ）。
        let (bbox, id) = run_op(&mut by_op, &clone_op()).expect("実行できる");
        run_op(&mut by_command, &region_op(Some("r1"))).expect("実行できる");
        // コマンドと同じ道（ユースケース）を直接呼ぶ。戻り値は使わない。
        clone_region(&mut by_command, &request).expect("写せる");

        // 保存先どうしの比べ（説明済み）。
        assert_eq!(by_op, by_command);
        // clone は id を採番しないので None。
        assert_eq!(id, None);
        // 組どうしを比べる。窓（4×3）の大きさ。
        assert_eq!((bbox.width, bbox.height), (4, 3));
        assert_eq!(clone_op().name(), "clone");
    }

    #[test]
    fn 指定した_id_が採番と違えば引数エラーで何も書かない() {
        let wrong = [
            region_op(Some("r2")),
            Op::Checkpoint {
                id: Some("cp-0002".to_string()),
                name: None,
            },
            Op::Rollback {
                id: Some("cp-0009".to_string()),
                restored_from: "cp-0001".to_string(),
            },
        ];

        for op in wrong {
            let mut store = stored();
            let before = store.clone();

            let failed = run_op(&mut store, &op).expect_err("失敗する");

            assert!(matches!(failed, Error::InvalidInput(_)));
            assert_eq!(store, before);
        }
    }

    #[test]
    fn patch_external_の元の画像が_blobs_に無いか大きすぎるか名前が変なら断る() {
        let paste = |source: ImageRef| {
            let mut store = stored();
            run_op(&mut store, &region_op(None)).expect("範囲");
            let op = Op::PatchExternal {
                place: PLACE,
                region: "r1".to_string(),
                source,
            };
            run_op(&mut store, &op).expect_err("失敗する")
        };
        let unknown = ImageRef {
            blob: "0".repeat(64),
            ..source_ref()
        };
        let huge = ImageRef {
            height: 8192,
            width: 8192,
            ..source_ref()
        };
        let strange = ImageRef {
            blob: "../project.json".to_string(),
            ..source_ref()
        };

        assert!(matches!(paste(unknown), Error::NotFound(_)));
        assert!(matches!(paste(huge), Error::InvalidInput(_)));
        assert!(matches!(paste(strange), Error::InvalidInput(_)));
    }
}
