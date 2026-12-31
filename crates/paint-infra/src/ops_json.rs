// apply が受け取る NDJSON（1 行が 1 つの JSON）を読んで、usecase の Op にする。JSON を読むのは infra の役目。
use paint_usecase::apply::{ApplyError, NumberedOp};
// parse_flip は、"none"・"horizontal"・"vertical" の文字を Flip にする関数。知らない名前は None。
use paint_usecase::clone::parse_flip;
use paint_usecase::error::Error;
use paint_usecase::filter::{FilterName, Scope};
// parse_shape は、"linear" か "radial" の文字を Shape にする関数。知らない名前は None。
use paint_usecase::gradient::parse_shape;
use paint_usecase::op::Op;
use paint_usecase::store::ImageRef;
use paint_usecase::{Place, Point, parse_color};
// Map は JSON のオブジェクト（名前 → 値）。Value は何でも入る JSON の値。
// from_value は、JSON の値（Value）を Rust の型に直す関数。形が合わなければ Err。
use serde_json::{Map, Value, from_value};

// type は型の別名。長い型の名前を短く呼ぶ。
pub(crate) type Fields = Map<String, Value>;

/// ops.ndjson を読む。1 行が 1 つの操作で、空白だけの行は飛ばす。行番号は 1 から数える。
/// # Errors
/// どれかの行が読めない、知らない op や項目がある、値の形が違うとき（2。`line` はその行）。
pub fn parse_ops(bytes: &[u8]) -> Result<Vec<NumberedOp>, ApplyError> {
    bytes
        // b'\n' は改行の 1 バイト。split は、区切りに合うところで分ける。enumerate は 0 からの番号を付ける。
        .split(|byte| *byte == b'\n')
        .enumerate()
        // filter は条件が true のものだけ残す。trim_ascii は前後の空白（CR も）を取る。
        .filter(|(_, line)| !line.trim_ascii().is_empty())
        .map(|(index, line)| numbered(index + 1, line))
        // Result の並びを collect すると、最初の Err があれば全体が Err、全部 Ok なら Ok(Vec) になる。
        .collect()
}

// 1 行を読んで、行番号を付ける。失敗の理由（文字）には、行番号つきのエラーを作る。
fn numbered(number: usize, line: &[u8]) -> Result<NumberedOp, ApplyError> {
    object_line(line)
        // and_then は、Ok のときだけ次の失敗しうる処理を続ける。
        .and_then(|fields| parse_op(&fields))
        .map(|op| NumberedOp { line: number, op })
        .map_err(|reason| line_error(number, reason))
}

// どれも引数エラー（終了コード 2）。
pub(crate) fn line_error(number: usize, reason: String) -> ApplyError {
    ApplyError {
        error: Error::InvalidInput(reason),
        line: Some(number),
    }
}

// 戻り値の型（Fields）に合わせて読むので、オブジェクトでない JSON（配列など）はここで失敗する。
pub(crate) fn object_line(line: &[u8]) -> Result<Fields, String> {
    serde_json::from_slice(line)
        .map_err(|error| format!("JSON のオブジェクトではありません: {error}"))
}

// op の名前で、読み方を選ぶ。
pub(crate) fn parse_op(fields: &Fields) -> Result<Op, String> {
    // is_some_and は「あって、条件も満たす」。type は省いてもよい。
    // ログを --blobs なしで渡したときは、直し方を出す。
    if fields.get("type").is_some_and(|kind| kind == "header") {
        return Err("ログを再生するには --blobs を付けてください".to_string());
    }
    if fields.get("type").is_some_and(|kind| kind != "op") {
        return Err("type は \"op\" だけです".to_string());
    }
    let name = text(fields, "op")?;
    // as_str は String を &str にする。文字の match は、最後に残りを受ける名前（other）が要る。
    match name.as_str() {
        "checkpoint" => checkpoint_op(fields),
        // clone の腕を足した（gradient と同じ。"文字" => 式 は、文字が合うときに式を実行する）。
        "clone" => clone_op(fields),
        "fill" => fill_op(fields),
        "filter" => filter_op(fields),
        // gradient の腕を足した。"文字" => 式 は、文字が合うときに式を実行する。
        "gradient" => gradient_op(fields),
        "patch_external" => patch_external_op(fields),
        "patch_self" => patch_self_op(fields),
        "region_add" => region_add_op(fields),
        "rollback" => rollback_op(fields),
        // "smudge" の名前の行は、smudge_op で読む。match の腕で、名前（文字）をそのまま比べる（説明済み）。
        "smudge" => smudge_op(fields),
        // op の名前 "stroke" の行は、stroke_op で読む。
        "stroke" => stroke_op(fields),
        other => Err(format!("知らない op です: {other}")),
    }
}

// 読む前に、知らない項目が無いかを known で確かめ、確かめた同じオブジェクトを受け取る。
fn checkpoint_op(fields: &Fields) -> Result<Op, String> {
    let fields = known(fields, &["type", "op", "id", "name"])?;
    Ok(Op::Checkpoint {
        id: optional_text(fields, "id")?,
        name: optional_text(fields, "name")?,
    })
}

// gradient_op と同じ形。失敗は、人が読む文（String）。
fn clone_op(fields: &Fields) -> Result<Op, String> {
    // known は、知らない項目があれば Err にして、借りた fields を返す（説明済み）。ここに無い名前（image や seq など）の行は断る。
    let fields = known(
        fields,
        &["type", "op", "region", "source", "dest", "rotate", "flip"],
    )?;
    // flip は省ける（省くと none）。rotate も省ける（省くと 0）。
    // optional_text は、無いか null なら None、文字なら Some(文字)。unwrap_or_else(|| 値) は、None のときだけクロージャを呼んで既定の値にする（説明済み）。
    let flip = optional_text(fields, "flip")?.unwrap_or_else(|| "none".to_string());

    // Ok(Op::Clone { ... }) は、成功の値として、Op の clone の形を返す。項目は名前順に並べる。
    Ok(Op::Clone {
        // xy は、[x, y] の項目を点（組）にする。? は、Err ならここで抜ける。
        dest: xy(fields, "dest")?,
        // &flip は、String を &str として借りる。parse_flip は Option<Flip>。ok_or_else は、None を Err(文) にする（クロージャは None のときだけ呼ばれる）。
        flip: parse_flip(&flip).ok_or_else(|| {
            format!("flip は none か horizontal か vertical にしてください: {flip}")
        })?,
        // text は、文字の項目を取り出す（説明済み）。
        region: text(fields, "region")?,
        // optional_number は、下の関数。無いか null なら None。unwrap_or(0.0) は、None のときの代わりの値（Option の中身が数なので、クロージャは要らない）。
        rotate: optional_number(fields, "rotate")?.unwrap_or(0.0),
        // dest と同じ。
        source: xy(fields, "source")?,
    })
}

fn fill_op(fields: &Fields) -> Result<Op, String> {
    let fields = known(fields, &["type", "op", "region", "color"])?;
    let color = text(fields, "color")?;

    Ok(Op::Fill {
        // 色の読み方は、fill の --color と同じ関数。map_err の |_| は、元のエラーを使わない。
        color: parse_color(&color)
            .map_err(|_| format!("color は #rrggbb か #rrggbbaa の形にしてください: {color}"))?,
        region: text(fields, "region")?,
    })
}

// stroke_op と同じ形。失敗は、人が読む文（String）。
fn filter_op(fields: &Fields) -> Result<Op, String> {
    let fields = known(fields, &["type", "op", "name", "strength", "region", "all"])?;
    let name = text(fields, "name")?;

    Ok(Op::Filter {
        name: FilterName::parse(&name)
            .ok_or_else(|| format!("name は hdr にしてください: {name}"))?,
        scope: match (
            optional_text(fields, "region")?,
            optional_bool(fields, "all")?,
        ) {
            (Some(id), None) => Scope::Region(id),
            (None, Some(true)) => Scope::All,
            _ => {
                return Err(
                    "region（範囲の id）か all（true）のどちらか 1 つだけを書いてください"
                        .to_string(),
                );
            }
        },
        strength: member(fields, "strength")?,
    })
}

fn gradient_op(fields: &Fields) -> Result<Op, String> {
    // known は、知らない項目があれば Err にして、借りた fields を返す（説明済み）。ここに無い名前（image や seq など）の行は断る。
    let fields = known(
        fields,
        &["type", "op", "region", "colors", "shape", "start", "end"],
    )?;
    // 色は文字の配列として読み、1 つずつ #rrggbb か #rrggbbaa にする（形が違えば断る）。
    // get で取り出し、cloned で複製し、無ければ unwrap_or_default の既定値（null）にする。null は、下の from_value が断る（stroke_op と同じ）。
    let colors = fields.get("colors").cloned().unwrap_or_default();
    // 左の型 Vec<String> が、from_value の読み先を決める。配列でない・文字でない要素があれば Err になり、map_err で文に変えて ? で抜ける。|_| は Err の中身を使わない印。
    let names: Vec<String> =
        from_value(colors).map_err(|_| "colors は色の文字の配列にしてください".to_string())?;
    // shape は省ける（省くと linear）。
    // optional_text は、無いか null なら None、文字なら Some(文字)。unwrap_or_else(|| 値) は、None のときだけクロージャを呼んで既定の値にする。
    let shape = optional_text(fields, "shape")?.unwrap_or_else(|| "linear".to_string());

    // Ok(Op::Gradient { ... }) は、成功の値として、Op の gradient の形を返す。
    Ok(Op::Gradient {
        // names.iter() は文字を 1 つずつ借りて出す。.map(|name| ...) で 1 つずつ Rgba にする。
        colors: names
            .iter()
            .map(|name| {
                // parse_color は文を Rgba にする。失敗したら、色の文字を入れた文に変える（format! の {name} は、変数を埋める）。
                parse_color(name).map_err(|_| {
                    format!("colors は #rrggbb か #rrggbbaa の形にしてください: {name}")
                })
            })
            // collect::<Result<_, _>>() は、Result の並びを、1 つの Result にまとめる。途中で Err があれば最初の Err になる（_ は、型を Rust に決めさせる）。? で Err ならここで抜け、Ok なら Vec<Rgba> になる。
            .collect::<Result<_, _>>()?,
        // xy は、下の関数。[x, y] の項目を点（組）にする。
        end: xy(fields, "end")?,
        // text は、文字の項目を取り出す（無い・文字でないなら Err）。
        region: text(fields, "region")?,
        // &shape は、String を &str として借りる。parse_shape は Option<Shape>。ok_or_else は、None を Err(文) にする（クロージャは None のときだけ呼ばれる）。
        shape: parse_shape(&shape)
            .ok_or_else(|| format!("shape は linear か radial にしてください: {shape}"))?,
        start: xy(fields, "start")?,
    })
}

// [x, y] の形の項目を点にして返す。
fn xy(fields: &Fields, name: &str) -> Result<Point, String> {
    // 無ければ null になり、from_value が断る。
    let found = fields.get(name).cloned().unwrap_or_default();

    // from_value は、作る型を戻り値の Result<Point, _> から決める。Point は (f64, f64) の組で、[x, y] の配列から読める。形が違えば Err で、人が読む文に変える。
    from_value(found).map_err(|_| format!("{name} は [x, y] にしてください"))
}

fn patch_external_op(fields: &Fields) -> Result<Op, String> {
    let fields = known(fields, &["type", "op", "region", "source", "place"])?;
    let source = known(object(fields, "source")?, &["blob", "width", "height"])?;
    // [x, y, w, h] は、配列を 4 つの名前に分けて受け取る書き方。個数は型で決まる。
    let [x, y, w, h] = array(fields, "place")?;

    Ok(Op::PatchExternal {
        place: Place {
            h: integer(h, "place の h")?,
            w: integer(w, "place の w")?,
            x: integer(x, "place の x")?,
            y: integer(y, "place の y")?,
        },
        region: text(fields, "region")?,
        source: ImageRef {
            blob: text(source, "blob")?,
            height: member(source, "height")?,
            width: member(source, "width")?,
        },
    })
}

fn patch_self_op(fields: &Fields) -> Result<Op, String> {
    let fields = known(fields, &["type", "op", "region", "offset"])?;
    let [dx, dy] = array(fields, "offset")?;

    Ok(Op::PatchSelf {
        offset: (integer(dx, "offset の dx")?, integer(dy, "offset の dy")?),
        region: text(fields, "region")?,
    })
}

fn region_add_op(fields: &Fields) -> Result<Op, String> {
    let fields = known(fields, &["type", "op", "region"])?;
    // smooth は、apply の入力だけが書ける（ログの行は log_json.rs が断る）。
    // known は、知らない項目があれば Err にする。&[...] は、許す名前の並び。smooth を足した。
    let region = known(
        object(fields, "region")?,
        &["id", "polygon", "feather", "smooth"],
    )?;
    let polygon = region
        .get("polygon")
        .and_then(Value::as_array)
        .ok_or_else(|| "polygon は点の配列にしてください".to_string())?;

    Ok(Op::RegionAdd {
        feather: region
            .get("feather")
            .and_then(Value::as_f64)
            .ok_or_else(|| "feather は数にしてください".to_string())?,
        id: optional_text(region, "id")?,
        polygon: polygon.iter().map(point).collect::<Result<_, _>>()?,
        // optional_bool は Result<Option<bool>, _>。? で Err を返し、unwrap_or(false) で、無い（None）なら false にする。
        smooth: optional_bool(region, "smooth")?.unwrap_or(false),
    })
}

fn rollback_op(fields: &Fields) -> Result<Op, String> {
    let fields = known(fields, &["type", "op", "id", "restored_from"])?;
    Ok(Op::Rollback {
        id: optional_text(fields, "id")?,
        restored_from: text(fields, "restored_from")?,
    })
}

// smudge の操作。points は [x, y] の配列、width と strength は数。
// rollback_op や stroke_op と同じ形（説明済み）。失敗は、人が読む文（String）。
fn smudge_op(fields: &Fields) -> Result<Op, String> {
    // known は、知らない項目があれば Err にして、借りた fields を返す（説明済み）。許す名前は、type・op・points・width・strength・region。
    let fields = known(
        fields,
        &["type", "op", "points", "width", "strength", "region"],
    )?;
    // get は Option<&Value>。cloned で複製し、無ければ unwrap_or_default の既定値（null）にする。null は、下の from_value が断る（stroke_op と同じ）。
    let points = fields.get("points").cloned().unwrap_or_default();

    // Op::Smudge { ... } で、操作の値を作る。最後の式なので、Ok で包んで返す。
    Ok(Op::Smudge {
        // from_value は、JSON の値を、左の型（Vec<Point>）に直す（説明済み）。形が違えば Err。map_err で、人が読む文にして、? で抜ける。|_| は、元のエラーの中身を使わない引数。
        points: from_value(points)
            .map_err(|_| "points は [x, y] の配列にしてください".to_string())?,
        // region は省ける（省くと範囲を使わない）。
        region: optional_text(fields, "region")?,
        // number は、下の関数。数の項目を取り出す（無い・数でない・null なら Err）。
        strength: number(fields, "strength")?,
        width: number(fields, "width")?,
    })
}

// rollback_op などと同じ形。失敗は、人が読む文（String）。
fn stroke_op(fields: &Fields) -> Result<Op, String> {
    // known は、知らない項目があれば Err にして、借りた fields を返す。同じ名前の fields で作り直す（前の fields は使わなくなる）。
    let fields = known(
        fields,
        &[
            "type", "op", "points", "widths", "color", "feather", "region",
        ],
    )?;
    // text は、文字の項目を取り出す（無い・文字でないなら Err）。
    let color = text(fields, "color")?;
    // 点は [x, y] の組の配列、太さは数の配列として、そのまま読む（形が違えば断る）。
    // get は Option<&Value>。cloned で複製し、無ければ unwrap_or_default の既定値（Value では null）にする。null は、下の from_value が断る。
    let points = fields.get("points").cloned().unwrap_or_default();
    // 太さも同じ。
    let widths = fields.get("widths").cloned().unwrap_or_default();

    Ok(Op::Stroke {
        // parse_color は、#rrggbb か #rrggbbaa を Rgba にする。Err の中身は使わないので、クロージャの引数は |_|。
        color: parse_color(&color)
            .map_err(|_| format!("color は #rrggbb か #rrggbbaa の形にしてください: {color}"))?,
        // and_then は、Some のときだけ次の関数を呼ぶ。Value::as_f64 は、数でなければ None（関数の名前をそのまま渡せる）。ok_or_else は、None を Err(文) にする。
        feather: fields
            .get("feather")
            .and_then(Value::as_f64)
            .ok_or_else(|| "feather は数にしてください".to_string())?,
        // from_value は、作る型を左のフィールド（Vec<Point>）から決める。(f64, f64) の組は、[x, y] の配列から読める。形が違えば Err。
        points: from_value(points)
            .map_err(|_| "points は [x, y] の配列にしてください".to_string())?,
        // region は省ける（省くと範囲を使わない）。
        region: optional_text(fields, "region")?,
        // 太さは Vec<f64>。数でない要素や、配列でない値は Err。
        widths: from_value(widths).map_err(|_| "widths は数の配列にしてください".to_string())?,
    })
}

// <'a> は借りる長さの名前。返す借用は、受け取った fields と同じ長さだけ有効。
pub(crate) fn known<'a>(fields: &'a Fields, names: &[&str]) -> Result<&'a Fields, String> {
    // keys は名前の一覧、find は条件に合う最初の 1 つ、contains は含むか。
    match fields.keys().find(|key| !names.contains(&key.as_str())) {
        Some(key) => Err(format!("知らない項目です: {key}")),
        None => Ok(fields),
    }
}

pub(crate) fn text(fields: &Fields, name: &str) -> Result<String, String> {
    optional_text(fields, name)?.ok_or_else(|| format!("{name} がありません"))
}

// 無いか null は None。文字でない値は断る。
fn optional_text(fields: &Fields, name: &str) -> Result<Option<String>, String> {
    match fields.get(name) {
        // | は「または」。項目が無いか null なら、Ok(None)（省いた）。
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(found)) => Ok(Some(found.clone())),
        Some(_) => Err(format!("{name} は文字にしてください")),
    }
}

// 数の項目。無いか数でなければ断る。
// optional_number を呼んで、「無い」を Err にするだけの関数。fields は借りた JSON のオブジェクト、name は項目の名前。成功は数（f64）。
fn number(fields: &Fields, name: &str) -> Result<f64, String> {
    // optional_number(..)? の結果は Option<f64>。ok_or_else は、None のときだけ、関数で Err を作る（説明済み）。|| format!(..) は、引数の無いクロージャ。{name} は、変数をそのまま埋める。
    optional_number(fields, name)?.ok_or_else(|| format!("{name} がありません"))
}

// 無いか null は None。数でない値は断る。
// optional_text と同じ形で、数（f64）を読む。Result<Option<f64>, String> は、失敗（文）か、成功（数が「ある」か「無い」か）。
fn optional_number(fields: &Fields, name: &str) -> Result<Option<f64>, String> {
    // get は Option<&Value>（説明済み）。形ごとに分ける。
    match fields.get(name) {
        // | は「どちらでも」。無いか null は、省いたことにする（説明済み）。
        None | Some(Value::Null) => Ok(None),
        // Value::Number(found) は、JSON の数。found.as_f64() は、小数として読めれば Some(f64)。JSON の整数 1 も 1.0 になる。
        Some(Value::Number(found)) => Ok(found.as_f64()),
        // _ は何でも合う。文字・配列などは Err（optional_bool と同じ）。{name} は、変数の値を埋める。
        Some(_) => Err(format!("{name} は数にしてください")),
    }
}

// 無いか null は None。true か false 以外の値は断る。
// optional_text と同じ形で、bool を読む。
fn optional_bool(fields: &Fields, name: &str) -> Result<Option<bool>, String> {
    // get は Option<&Value>。形ごとに分ける。
    match fields.get(name) {
        None | Some(Value::Null) => Ok(None),
        // Value::Bool(found) の found は &bool。* で借りを外して bool にし、Some に包む。
        Some(Value::Bool(found)) => Ok(Some(*found)),
        // _ は何でも合う。数・文字・配列などは Err。{name} は引数の値。
        Some(_) => Err(format!("{name} は true か false にしてください")),
    }
}

pub(crate) fn object<'a>(fields: &'a Fields, name: &str) -> Result<&'a Fields, String> {
    fields
        .get(name)
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{name} はオブジェクトにしてください"))
}

// const N: usize は、長さを型の引数にする書き方。&[Value; N] は、ちょうど N 個の配列の借用。
fn array<'a, const N: usize>(fields: &'a Fields, name: &str) -> Result<&'a [Value; N], String> {
    fields
        .get(name)
        .and_then(Value::as_array)
        // try_into は、長さが N のときだけ配列に変える。ok() は Result を Option にする。
        .and_then(|items| items.as_slice().try_into().ok())
        .ok_or_else(|| format!("{name} は {N} 個の数の配列にしてください"))
}

// <T: TryFrom<i64>> は、i64 から変えられる型 T なら何でもよい関数（i32 や u32）。
pub(crate) fn integer<T: TryFrom<i64>>(value: &Value, name: &str) -> Result<T, String> {
    value
        .as_i64()
        .and_then(|number| T::try_from(number).ok())
        .ok_or_else(|| format!("{name} は範囲内の整数にしてください"))
}

// オブジェクトの項目を整数で読む。無ければ null として扱い、失敗にする。
pub(crate) fn member<T: TryFrom<i64>>(fields: &Fields, name: &str) -> Result<T, String> {
    integer(fields.get(name).unwrap_or(&Value::Null), name)
}

// 点は [x, y] の 2 つの数。
fn point(value: &Value) -> Result<Point, String> {
    let coords = value.as_array().map(Vec::as_slice);
    if let Some([x, y]) = coords
        && let (Some(x), Some(y)) = (x.as_f64(), y.as_f64())
    {
        return Ok((x, y));
    }

    Err("polygon の点は [x, y] の形にしてください".to_string())
}

#[cfg(test)]
mod tests {
    use super::parse_ops;
    use crate::project_json::log_line_json;
    use paint_usecase::apply::NumberedOp;
    use paint_usecase::error::Error;
    use paint_usecase::filter::{FilterName, Scope};
    use paint_usecase::op::Op;
    use paint_usecase::store::{ImageRef, LogLine, Region};
    // Shape を足した（gradient のテストで使う）。
    // テストで使う Flip を足した。
    use paint_usecase::{Flip, Place, Rgba, Shape};

    const RED: Rgba = [255, 0, 16, 128];

    fn image(blob: &str) -> ImageRef {
        ImageRef {
            blob: blob.to_string(),
            height: 3,
            width: 4,
        }
    }

    // ログの行と、それと同じ意味の操作の組。まず、画像を書き換えないもの。
    fn state_pairs() -> Vec<(LogLine, Op)> {
        let region = Region {
            feather: 0.1,
            id: "r2".to_string(),
            polygon: vec![(0.1, 0.2), (3.0, 0.0), (0.0, 2.7)],
        };
        vec![
            (
                LogLine::Checkpoint {
                    id: "cp-0001".to_string(),
                    image: image("a"),
                    name: None,
                    seq: 2,
                },
                Op::Checkpoint {
                    id: Some("cp-0001".to_string()),
                    name: None,
                },
            ),
            (
                LogLine::RegionAdd {
                    region: region.clone(),
                    seq: 6,
                },
                Op::RegionAdd {
                    feather: region.feather,
                    id: Some(region.id),
                    polygon: region.polygon,
                    // 新しい項目。smooth を省いた行と同じ意味なので false。
                    smooth: false,
                },
            ),
            (
                LogLine::Rollback {
                    id: "cp-0002".to_string(),
                    image: image("a"),
                    restored_from: "cp-0001".to_string(),
                    seq: 7,
                },
                Op::Rollback {
                    id: Some("cp-0002".to_string()),
                    restored_from: "cp-0001".to_string(),
                },
            ),
        ]
    }

    // stroke の行と、それと同じ意味の操作の組。
    // 組 ( , ) で、ログの行と、同じ意味の操作を返す。
    fn stroke_pair() -> (LogLine, Op) {
        (
            // RED は、テストで使う色の定数。image("a") は、ImageRef を作るテストの補助。
            LogLine::Stroke {
                color: RED,
                feather: 0.5,
                image: image("a"),
                points: vec![(0.5, 1.0), (7.0, -2.5)],
                region: None,
                seq: 8,
                widths: vec![3.0, 0.0],
            },
            Op::Stroke {
                color: RED,
                feather: 0.5,
                points: vec![(0.5, 1.0), (7.0, -2.5)],
                region: None,
                widths: vec![3.0, 0.0],
            },
        )
    }

    // smudge の行と、それと同じ意味の操作の組。
    // 戻り値は組 (LogLine, Op)（clone_pair と同じ。説明済み）。同じ意味の、ログの行と操作を返す。
    fn filter_pairs() -> [(LogLine, Op); 2] {
        [Scope::Region("r2".to_string()), Scope::All].map(|scope| {
            (
                LogLine::Filter {
                    image: image("a"),
                    name: FilterName::Hdr,
                    scope: scope.clone(),
                    seq: 9,
                    strength: 60,
                },
                Op::Filter {
                    name: FilterName::Hdr,
                    scope,
                    strength: 60,
                },
            )
        })
    }

    fn smudge_pair() -> (LogLine, Op) {
        (
            // ログの行。image("a") は、名前 "a" の画像の参照を作るテストの補助。
            LogLine::Smudge {
                image: image("a"),
                // vec![...] で点の並びを作る。(0.5, 1.0) の組が 1 点。負の値（-2.5）も、そのまま書かれることを確かめる。
                points: vec![(0.5, 1.0), (7.0, -2.5)],
                region: None,
                seq: 11,
                strength: 0.75,
                width: 9.0,
            },
            // 同じ意味の操作。ログの行にある image と seq は持たない。
            Op::Smudge {
                points: vec![(0.5, 1.0), (7.0, -2.5)],
                region: None,
                strength: 0.75,
                width: 9.0,
            },
        )
    }

    // clone の行と、それと同じ意味の操作の組。
    // stroke_pair と同じ形（説明済み）。組 ( , ) で、ログの行と、同じ意味の操作を返す。
    fn clone_pair() -> (LogLine, Op) {
        (
            // ログの行。image と seq を持つ。image("a") は、ImageRef を作るテストの補助（説明済み）。
            LogLine::Clone {
                // 点は (x, y) の組。負の数も書ける。
                dest: (2.5, -1.0),
                flip: Flip::Vertical,
                image: image("a"),
                region: "r1".to_string(),
                rotate: -90.5,
                seq: 10,
                source: (0.5, 4.0),
            },
            // 同じ意味の操作。image と seq は持たない（ログに書くときだけ付く）。
            Op::Clone {
                dest: (2.5, -1.0),
                flip: Flip::Vertical,
                region: "r1".to_string(),
                rotate: -90.5,
                source: (0.5, 4.0),
            },
        )
    }

    // gradient の行と、それと同じ意味の操作の組。
    // stroke_pair と同じ形。(A, B) の組を返す。
    fn gradient_pair() -> (LogLine, Op) {
        (
            // 1 つ目は、ログの行。image と seq は、操作には無い項目。
            LogLine::Gradient {
                colors: vec![RED, [0, 0, 255, 255]],
                end: (7.0, -2.5),
                image: image("a"),
                region: "r1".to_string(),
                seq: 9,
                shape: Shape::Radial,
                start: (0.5, 1.0),
            },
            // 2 つ目は、同じ意味の操作。image と seq が無い。
            Op::Gradient {
                colors: vec![RED, [0, 0, 255, 255]],
                end: (7.0, -2.5),
                region: "r1".to_string(),
                shape: Shape::Radial,
                start: (0.5, 1.0),
            },
        )
    }

    // 画像を書き換える操作の組。
    fn paint_pairs() -> Vec<(LogLine, Op)> {
        let place = Place {
            h: 2,
            w: 3,
            x: -1,
            y: 0,
        };
        vec![
            (
                LogLine::Fill {
                    color: RED,
                    image: image("a"),
                    region: "r1".to_string(),
                    seq: 3,
                },
                Op::Fill {
                    color: RED,
                    region: "r1".to_string(),
                },
            ),
            (
                LogLine::PatchExternal {
                    image: image("a"),
                    place,
                    region: "r1".to_string(),
                    seq: 4,
                    source: image("b"),
                },
                Op::PatchExternal {
                    place,
                    region: "r1".to_string(),
                    source: image("b"),
                },
            ),
            (
                LogLine::PatchSelf {
                    image: image("a"),
                    offset: (-2, 5),
                    region: "r1".to_string(),
                    seq: 5,
                },
                Op::PatchSelf {
                    offset: (-2, 5),
                    region: "r1".to_string(),
                },
            ),
        ]
    }

    #[test]
    fn ログの_op_の行から_seq_と_image_を除いた形を読める() {
        // into_iter は中身を順に取り出し、chain は 2 つの並びをつなぐ。
        for (line, op) in state_pairs()
            .into_iter()
            .chain(paint_pairs())
            // chain は、並びをつなぐ。[x] は 1 つだけの配列。
            // gradient_pair を足した。[a, b] は 2 つの要素の配列で、chain に渡せる。
            // clone_pair も足した（chain は説明済み）。
            // smudge_pair も足した（chain と [a, b, c, d] の配列は、説明済み）。
            .chain([stroke_pair(), gradient_pair(), clone_pair(), smudge_pair()])
            .chain(filter_pairs())
        {
            let mut value = log_line_json(&line);
            let fields = value.as_object_mut().expect("オブジェクト");
            fields.remove("seq");
            fields.remove("image");

            let parsed = parse_ops(value.to_string().as_bytes()).expect("読める");

            assert_eq!(parsed, [NumberedOp { line: 1, op }]);
        }
    }

    // shape を、無い・linear・radial・null の 4 とおりで書いた行を読んで、期待する Shape になるか確かめる。
    #[test]
    fn gradient_の_shape_は_linear_か_radial_で読み_省くと_linear() {
        // |shape: &str| は、引数に型を付けたクロージャ。後ろに足す shape の文を受け取って、gradient の 1 行（JSON の文字）を返す。
        let line = |shape: &str| {
            // format! は文字を組み立てる。{{ と }} は { と } の文字そのもの。\" は文字列の中の " 。最後の {shape} は、引数の文を埋める。
            format!(
                "{{\"op\":\"gradient\",\"region\":\"r1\",\"colors\":[\"#ff0000\",\"#0000ff80\"],\"start\":[0,0],\"end\":[4,1.5]{shape}}}"
            )
        };
        // [(a, b), ...] は組の配列。1 つ目は行の文字、2 つ目は読んだあとに期待する形。
        let cases = [
            // 省いた行。
            (line(""), Shape::Linear),
            // 書いた行。
            (line(",\"shape\":\"linear\""), Shape::Linear),
            (line(",\"shape\":\"radial\""), Shape::Radial),
            // null は、省いたのと同じ。
            (line(",\"shape\":null"), Shape::Linear),
        ];

        // for (a, b) in 配列 は、組を 2 つの変数に分けて 1 つずつ取り出す（説明済み）。
        for (text, expected) in cases {
            // parse_ops は、バイト列（as_bytes）から操作の並びを読む。expect(&text) は、失敗したときに行の文字を出す。
            let parsed = parse_ops(text.as_bytes()).expect(&text);

            // parsed[0] は 1 つ目の操作。.op がその中身。
            assert_eq!(
                parsed[0].op,
                // 期待する操作。色は #ff0000 → [255, 0, 0, 255]、#0000ff80 → [0, 0, 255, 128]。数は小数になる（4 → 4.0）。
                Op::Gradient {
                    colors: vec![[255, 0, 0, 255], [0, 0, 255, 128]],
                    end: (4.0, 1.5),
                    region: "r1".to_string(),
                    shape: expected,
                    start: (0.0, 0.0),
                },
                // assert_eq! の 3 つ目の引数は、落ちたときに出す文。{text} は変数を埋める。
                "{text}"
            );
        }
    }

    #[test]
    // rotate と flip を省いた行と、null にした行は、同じ操作として読めるか。
    fn clone_の_rotate_と_flip_は省ける_省くと_0_と_none() {
        // r#"..."# は、中に " を書ける文字列（説明済み）。rotate と flip を省いた行。
        let text = r#"{"op":"clone","region":"r1","source":[1,2],"dest":[3.5,4]}"#;
        // 読んだあとに期待する操作。省いたので、rotate は 0.0、flip は Flip::None。
        let expected = Op::Clone {
            dest: (3.5, 4.0),
            flip: Flip::None,
            region: "r1".to_string(),
            rotate: 0.0,
            source: (1.0, 2.0),
        };
        // rotate と flip を null にした行。null も、省いたのと同じ。
        let nulls = r#"{"op":"clone","region":"r1","source":[1,2],"dest":[3.5,4],"rotate":null,"flip":null}"#;

        // 2 つの行を、1 つずつ取り出す。
        for line in [text, nulls] {
            // parse_ops は、バイト列（as_bytes）から操作の並びを読む（説明済み）。expect(line) は、失敗したときに行の文字を出す。
            let parsed = parse_ops(line.as_bytes()).expect(line);

            // parsed[0] は 1 つ目の NumberedOp。.op は操作。最後の "{line}" は、失敗したとき出す文（変数を埋める）。
            assert_eq!(parsed[0].op, expected, "{line}");
        }
    }

    #[test]
    fn stroke_と_smudge_の_region_は文字で読み_省くか_null_なら範囲なし() {
        let stroke = |region: &str| {
            format!(
                "{{\"op\":\"stroke\",\"points\":[[1,1],[5,1]],\"widths\":[2],\"color\":\"#ff0000\",\"feather\":0{region}}}"
            )
        };
        let smudge = |region: &str| {
            format!(
                "{{\"op\":\"smudge\",\"points\":[[1,1],[5,1]],\"width\":5,\"strength\":0.5{region}}}"
            )
        };
        let cases = [
            ("", None),
            (",\"region\":null", None),
            (",\"region\":\"r1\"", Some("r1")),
        ];

        for (region, expected) in cases {
            let (a, b) = (stroke(region), smudge(region));
            let (a, b) = (
                parse_ops(a.as_bytes()).expect(&a),
                parse_ops(b.as_bytes()).expect(&b),
            );

            assert!(
                matches!(&a[0].op, Op::Stroke { region, .. } if region.as_deref() == expected),
                "{region}"
            );
            assert!(
                matches!(&b[0].op, Op::Smudge { region, .. } if region.as_deref() == expected),
                "{region}"
            );
        }
    }

    #[test]
    fn stroke_と_smudge_の_region_が文字でなければ行番号つきの引数エラーになる() {
        for text in [
            r##"{"op":"stroke","points":[[1,1]],"widths":[2],"color":"#ff0000","feather":0,"region":1}"##,
            r##"{"op":"smudge","points":[[1,1],[5,1]],"width":5,"strength":0.5,"region":["r1"]}"##,
        ] {
            let error = parse_ops(text.as_bytes()).expect_err(text);

            assert_eq!(error.line, Some(1), "{text}");
        }
    }

    #[test]
    fn filter_は_region_か_all_のどちらか_1_つだけで読める() {
        let line =
            |rest: &str| format!("{{\"op\":\"filter\",\"name\":\"hdr\",\"strength\":40{rest}}}");
        let good = [
            (",\"region\":\"r1\"", Scope::Region("r1".to_string())),
            (",\"all\":true", Scope::All),
            (
                ",\"region\":\"r1\",\"all\":null",
                Scope::Region("r1".to_string()),
            ),
        ];

        for (rest, scope) in good {
            let parsed = parse_ops(line(rest).as_bytes()).expect(rest);

            assert_eq!(
                parsed[0].op,
                Op::Filter {
                    name: FilterName::Hdr,
                    scope,
                    strength: 40
                }
            );
        }
    }

    #[test]
    fn filter_の誤りの行は行番号つきの引数エラーになる() {
        let bad = [
            "{\"op\":\"filter\",\"name\":\"hdr\",\"strength\":40}",
            "{\"op\":\"filter\",\"name\":\"hdr\",\"strength\":40,\"region\":\"r1\",\"all\":true}",
            "{\"op\":\"filter\",\"name\":\"hdr\",\"strength\":40,\"all\":false}",
            "{\"op\":\"filter\",\"name\":\"sepia\",\"strength\":40,\"all\":true}",
            "{\"op\":\"filter\",\"strength\":40,\"all\":true}",
            "{\"op\":\"filter\",\"name\":\"hdr\",\"all\":true}",
            "{\"op\":\"filter\",\"name\":\"hdr\",\"strength\":4.5,\"all\":true}",
            "{\"op\":\"filter\",\"name\":\"hdr\",\"strength\":-1,\"all\":true}",
            "{\"op\":\"filter\",\"name\":\"hdr\",\"strength\":40,\"all\":true,\"view\":\"vp-0001\"}",
        ];

        for text in bad {
            let failed = parse_ops(format!("\n{text}").as_bytes()).expect_err(text);

            assert_eq!(failed.line, Some(2), "{text}");
            assert!(matches!(failed.error, Error::InvalidInput(_)), "{text}");
        }
    }

    #[test]
    fn region_add_の_smooth_は_true_か_false_で読み_省くと_false() {
        // 引数に型を付けたクロージャ。smooth の文を後ろに足した region_add の行を作る。
        let line = |smooth: &str| {
            // format! の中の {{ と }} は { と } の 1 文字。値を埋めるのは {smooth} だけ。
            format!(
                "{{\"op\":\"region_add\",\"region\":{{\"polygon\":[[0,0],[3,0],[0,3]],\"feather\":0{smooth}}}}}"
            )
        };
        // (行, 期待する smooth) の組の配列。省く・false・true・null の 4 つ。
        let cases = [
            (line(""), false),
            (line(",\"smooth\":false"), false),
            (line(",\"smooth\":true"), true),
            (line(",\"smooth\":null"), false),
        ];

        // 組を text と expected に分けて、1 つずつ取り出す。
        for (text, expected) in cases {
            // as_bytes で byte の並びにして渡す。expect は、Err なら &text を添えて panic。
            let parsed = parse_ops(text.as_bytes()).expect(&text);

            assert!(
                // matches! の形に if を足すと、形が合って、かつ条件を満たすか。{ smooth, .. } は smooth だけ取り出し、.. は残りの項目を使わない印。parsed[0] は最初の要素。
                matches!(parsed[0].op, Op::RegionAdd { smooth, .. } if smooth == expected),
                "{text}"
            );
        }
    }

    #[test]
    fn region_add_の_smooth_が_true_か_false_でなければ行番号つきの引数エラーになる() {
        // 文字の配列。"true" は、文字の true（bool の true ではない）。1・0・[] も bool ではない。
        for smooth in ["\"true\"", "1", "0", "[]"] {
            // {{ と }} は { と } の 1 文字。{smooth} は変数の値。
            let text = format!(
                "{{\"op\":\"region_add\",\"region\":{{\"polygon\":[[0,0],[3,0],[0,3]],\"feather\":0,\"smooth\":{smooth}}}}}"
            );

            // expect_err は、Err の中身を取り出す（Ok なら panic）。
            let failed = parse_ops(text.as_bytes()).expect_err(&text);

            // 入力は 1 行だけなので、行番号は Some(1)。
            assert_eq!(failed.line, Some(1), "{text}");
            assert!(matches!(failed.error, Error::InvalidInput(_)), "{text}");
        }
    }

    #[test]
    fn id_と_name_と_type_は省ける_空の行は飛ばして行番号は数える() {
        let text = "\n  \r\n{\"op\":\"checkpoint\"}\r\n\n{\"op\":\"rollback\",\"restored_from\":\"cp-0001\"}";

        let parsed = parse_ops(text.as_bytes()).expect("読める");

        let lines: Vec<usize> = parsed.iter().map(|numbered| numbered.line).collect();
        assert_eq!(lines, [3, 5]);
        assert_eq!(
            parsed[0].op,
            Op::Checkpoint {
                id: None,
                name: None
            }
        );
    }

    #[test]
    fn 知らない_op_や項目や形の違う値は行番号つきの引数エラーになる() {
        let bad = [
            "[]",
            "{",
            "{}",
            r#"{"op":"init"}"#,
            r#"{"op":"smudge"}"#,
            r#"{"type":"header","op":"checkpoint"}"#,
            r#"{"op":"checkpoint","seq":1}"#,
            r#"{"op":"checkpoint","name":1}"#,
            r#"{"op":"fill","region":"r1","color":"red"}"#,
            r##"{"op":"fill","region":"r1","color":"#ff0000","image":{}}"##,
            r##"{"op":"fill","color":"#ff0000"}"##,
            r#"{"op":"patch_self","region":"r1","offset":[1]}"#,
            r#"{"op":"patch_self","region":"r1","offset":[1.5,2]}"#,
            r#"{"op":"patch_self","region":"r1","offset":[2147483648,0]}"#,
            r#"{"op":"patch_external","region":"r1","source":{"blob":"a","width":4,"height":3,"x":1},"place":[0,0,1,1]}"#,
            r#"{"op":"patch_external","region":"r1","source":{"blob":"a","width":-4,"height":3},"place":[0,0,1,1]}"#,
            r#"{"op":"patch_external","region":"r1","source":{"blob":"a","width":4},"place":[0,0,1,1]}"#,
            r#"{"op":"region_add","region":{"polygon":[[0,0],[1,0],[0]],"feather":0}}"#,
            r#"{"op":"region_add","region":{"polygon":[],"feather":"0"}}"#,
            r#"{"op":"region_add","region":{"polygon":[],"feather":0,"color":1}}"#,
            r#"{"op":"rollback"}"#,
            // stroke の誤りの行。r##"..."## は、中に " や # を書ける文字列（"#ff0000" の "# が出てくるので、# を 2 つにしている）。feather が無い。
            r##"{"op":"stroke","points":[[1,1]],"widths":[2],"color":"#ff0000"}"##,
            // feather が文字。
            r##"{"op":"stroke","points":[[1,1]],"widths":[2],"color":"#ff0000","feather":"0"}"##,
            // color が名前（#rrggbb の形でない）。
            r##"{"op":"stroke","points":[[1,1]],"widths":[2],"color":"red","feather":0}"##,
            // 点が数 1 つだけ（[x, y] でない）。
            r##"{"op":"stroke","points":[[1]],"widths":[2],"color":"#ff0000","feather":0}"##,
            // 太さが文字。
            r##"{"op":"stroke","points":[[1,1]],"widths":["2"],"color":"#ff0000","feather":0}"##,
            // 太さが配列でない。
            r##"{"op":"stroke","points":[[1,1]],"widths":2,"color":"#ff0000","feather":0}"##,
            // 点が文字。
            r##"{"op":"stroke","points":"1,1","widths":[2],"color":"#ff0000","feather":0}"##,
            // points が無い。
            r##"{"op":"stroke","widths":[2],"color":"#ff0000","feather":0}"##,
            // 項目の名前が width（widths ではない）。知らない項目として断られる。
            r##"{"op":"stroke","points":[[1,1]],"width":[2],"color":"#ff0000","feather":0}"##,
            // clone の誤りの行。source が無い。
            r##"{"op":"clone","region":"r1","dest":[1,0]}"##,
            // dest が [x, y] でない。
            r##"{"op":"clone","region":"r1","source":[0,0],"dest":[1]}"##,
            // rotate が数でない。
            r##"{"op":"clone","region":"r1","source":[0,0],"dest":[1,0],"rotate":"90"}"##,
            // flip が知らない名前。
            r##"{"op":"clone","region":"r1","source":[0,0],"dest":[1,0],"flip":"both"}"##,
            // flip が文字でない。
            r##"{"op":"clone","region":"r1","source":[0,0],"dest":[1,0],"flip":1}"##,
            // 知らない項目（offset）。
            r##"{"op":"clone","region":"r1","source":[0,0],"dest":[1,0],"offset":[1,0]}"##,
            // gradient の誤りの行。region が無い。
            r##"{"op":"gradient","colors":["#ff0000","#0000ff"],"start":[0,0],"end":[1,0]}"##,
            // colors が無い。
            r##"{"op":"gradient","region":"r1","start":[0,0],"end":[1,0]}"##,
            // colors が文字（配列でない）。
            r##"{"op":"gradient","region":"r1","colors":"#ff0000","start":[0,0],"end":[1,0]}"##,
            // colors の中に、色でない文字がある。
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","blue"],"start":[0,0],"end":[1,0]}"##,
            // colors の中が文字でない。
            r##"{"op":"gradient","region":"r1","colors":["#ff0000",1],"start":[0,0],"end":[1,0]}"##,
            // start が無い。
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"end":[1,0]}"##,
            // end が 3 つの数（[x, y] でない）。
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"start":[0,0],"end":[1,0,0]}"##,
            // start が文字。
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"start":"0,0","end":[1,0]}"##,
            // shape が知らない名前。
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"start":[0,0],"end":[1,0],"shape":"conic"}"##,
            // shape が文字でない。
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"start":[0,0],"end":[1,0],"shape":1}"##,
            // 知らない項目（color）。
            r##"{"op":"gradient","region":"r1","colors":["#ff0000","#0000ff"],"start":[0,0],"end":[1,0],"color":"#ff0000"}"##,
        ];

        for line in bad {
            let text = format!("{{\"op\":\"checkpoint\"}}\n{line}\n");

            let failed = parse_ops(text.as_bytes()).expect_err(line);

            assert_eq!(failed.line, Some(2), "{line}");
            assert!(matches!(failed.error, Error::InvalidInput(_)), "{line}");
        }
    }

    #[test]
    fn smudge_の誤りの行は行番号つきの引数エラーになる() {
        // 誤りの行の配列。r##"..."## は、中に " を書ける文字列（説明済み）。どれも、1 か所だけ誤っている。
        let bad = [
            // points が無い。
            r##"{"op":"smudge","width":5,"strength":0.5}"##,
            // points が [x, y] の配列でない。
            r##"{"op":"smudge","points":[[1]],"width":5,"strength":0.5}"##,
            // width が無い。
            r##"{"op":"smudge","points":[[1,1],[5,1]],"strength":0.5}"##,
            // width が文字。
            r##"{"op":"smudge","points":[[1,1],[5,1]],"width":"5","strength":0.5}"##,
            // strength が無い。
            r##"{"op":"smudge","points":[[1,1],[5,1]],"width":5}"##,
            // strength が null。
            r##"{"op":"smudge","points":[[1,1],[5,1]],"width":5,"strength":null}"##,
            // 知らない項目（widths は stroke の名前）。
            r##"{"op":"smudge","points":[[1,1],[5,1]],"widths":[5],"strength":0.5}"##,
        ];

        // for line in bad は、配列の要素（&str）を 1 つずつ回す。
        for line in bad {
            // format! で、1 行目の checkpoint（正しい行）と、誤りの行を、改行でつないだ文字を作る。{{ と }} は、{ と } の文字そのもの（説明済み）。{line} は、変数を埋める。誤りは 2 行目になる。
            let text = format!("{{\"op\":\"checkpoint\"}}\n{line}\n");

            // parse_ops は、文字（のバイト）から操作の並びを読む関数。as_bytes() は、文字をバイト列として借りる。expect_err(メッセージ) は、Err の中身を取り出し、Ok なら落ちる（expect の反対。説明済み）。
            let failed = parse_ops(text.as_bytes()).expect_err(line);

            // failed.line は Option<usize>。Some(2) は、2 行目の誤り。{line} は、落ちたときに、どの行かを出す。
            assert_eq!(failed.line, Some(2), "{line}");
            // 誤りの種類が InvalidInput（引数の誤り）の形か。matches! は説明済み。
            assert!(matches!(failed.error, Error::InvalidInput(_)), "{line}");
        }
    }
}
