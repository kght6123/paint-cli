// 保存する JSON の形を決める。ここだけが、ファイルの中の名前（"seq" など）を知っている。
// project.json を読むとき、壊れていれば paint の Error にして返す。
// Point は (f64, f64) の別名（座標の組）。paint-usecase が paint-domain から再公開したものを使う。
// flip_name は、Flip を "none"・"horizontal"・"vertical" の文字にする関数（paint-usecase の clone.rs）。
use paint_usecase::clone::flip_name;
use paint_usecase::error::Error;
use paint_usecase::filter::{FilterName, Scope};
use paint_usecase::store::{
    Checkpoint, FORMAT_VERSION, ImageRef, LogLine, Project, Region, checkpoint_number,
    region_number,
};
// format_color は、色を小文字の #rrggbbaa にする（paint-usecase が paint-domain から再公開したもの）。
// Place は、paint-usecase が paint-domain から再公開したもの（infra は domain に直接つながらない）。MAX_FEATHER は、feather の上限（project.json を読むときの確かめに使う）。
// shape_name は、Shape を "linear" か "radial" の文字にする関数。paint_usecase::gradient は、usecase の gradient.rs のファイル。
use paint_usecase::gradient::shape_name;
// Shape は、色の並べ方の型（paint-usecase が paint-domain から再公開したもの。これも infra は domain に直接つながらない）。{ } の中に並べて、まとめて使えるようにする。
// Flip は、裏返しの向きの enum（paint-usecase が paint-domain から再公開したもの）。
use paint_usecase::{Flip, MAX_FEATHER, Place, Point, Rgba, Shape, format_color};
// BTreeSet は、重ならない値の集まり（標準ライブラリ）。
use std::collections::BTreeSet;
// Value は、JSON の値を表す型。json! は、JSON を書いたとおりに作るマクロ。
use serde_json::{Value, json};

#[must_use]
/// ログの1行を JSON にする。先頭の "type" は、ヘッダ（header）か操作（op）かの印。
pub fn log_line_json(line: &LogLine) -> Value {
    match line {
        // Checkpoint の行は、長いので別の関数（checkpoint_log_json）に分ける。
        LogLine::Checkpoint {
            id,
            image,
            name,
            seq,
        } => checkpoint_log_json(id, image, name.as_deref(), *seq),
        // header の行も、別の関数（header_log_json）に分ける。format は Copy の数なので、* で値を取り出す。
        LogLine::Header {
            app_version,
            format,
            input_blake3,
        } => header_log_json(app_version, *format, input_blake3),
        // init の行も、別の関数に分けた。*seq は、借りている値の中身を取り出す（u64 は Copy）。
        LogLine::Init { image, seq } => init_log_json(image, *seq),
        // RegionAdd { region, seq } は、名前つきの { } で持つ形を、中の値の名前のまま取り出す。行は別の関数（region_add_log_json）に分ける。
        LogLine::RegionAdd { region, seq } => region_add_log_json(region, *seq),
        // rollback の行は、別の関数（rollback_log_json）に分ける。
        LogLine::Rollback {
            id,
            image,
            restored_from,
            seq,
        } => rollback_log_json(id, image, restored_from, *seq),
        // smudge の行も別の関数に分ける。points は元の点のまま書く。
        LogLine::Smudge {
            image,
            points,
            region,
            seq,
            strength,
            width,
        } => with_region(
            smudge_log_json(image, points, *seq, *strength, *width),
            region.as_deref(),
        ),
        // stroke の行も別の関数に分ける。points と widths は、元の点と太さのまま書く。
        // color・feather・seq は Copy なので * で取り出す。image・points・widths は借りたまま渡す（&Vec<Point> は &[Point] としても渡せる）。
        LogLine::Stroke {
            color,
            feather,
            image,
            points,
            region,
            seq,
            widths,
        } => with_region(
            stroke_log_json(*color, *feather, image, points, *seq, widths),
            region.as_deref(),
        ),
        // 画像を塗る行は、paint_log_json に分けた（match を短く保つため）。
        // { .. } は、中のフィールドを見ない書き方（説明済み）。| は「どれか1つに当てはまれば」で、いくつかの形を1つの腕にまとめる。
        // line は、すでに借りている &LogLine なので、そのまま渡せる。
        LogLine::Clone { .. }
        | LogLine::Fill { .. }
        | LogLine::Filter { .. }
        | LogLine::Gradient { .. }
        | LogLine::PatchExternal { .. }
        | LogLine::PatchSelf { .. } => paint_log_json(line),
    }
}

// 画像を塗る行（fill・gradient・patch・stroke）の JSON。ほかの行は、log_line_json が作る。
// fn の引数と戻り値の書き方は、log_line_json と同じ（&LogLine は借りた参照、Value は JSON の値）。
fn paint_log_json(line: &LogLine) -> Value {
    // 上の log_line_json と同じ match。これは、画像を塗る形ごとに JSON を作る。
    match line {
        // clone の行も別の関数に分ける。組と数と向きは * で値を取り出す。
        // Clone { 名前, ... } は、名前つきの値を取り出す（Fill と同じ）。名前は、そのまま変数になる。
        LogLine::Clone {
            dest,
            flip,
            image,
            region,
            rotate,
            seq,
            source,
            // dest・source は Copy の組、flip は Copy の enum、rotate は f64、seq は u64 なので、* で値を取り出す。image と region は借りたまま渡す。
        } => clone_log_json(*dest, *flip, image, region, *rotate, *seq, *source),
        // Fill { 名前, ... } のように、名前つきの値を取り出す。名前は、そのまま変数になる（Header も同じ）。
        // fill の行も別の関数（fill_log_json）に分ける。color は借りた値（&[u8; 4]）なので、* で値を取り出して渡す。
        LogLine::Fill {
            color,
            image,
            region,
            seq,
        } => fill_log_json(*color, image, region, *seq),
        LogLine::Filter {
            image,
            name,
            scope,
            seq,
            strength,
        } => filter_log_json(image, *name, scope, *seq, *strength),
        // gradient の行も別の関数に分ける。色の並びは借りたまま、組と数は * で値を取り出す。
        // Gradient { 名前, ... } は、名前つきの値を取り出す（Fill と同じ）。名前は、そのまま変数になる。
        LogLine::Gradient {
            // colors は借りた Vec<Rgba>。そのまま渡すと、受け取る側の &[Rgba] として読める。
            colors,
            // end と start は (f64, f64) の組（Point）、shape は Copy の列挙。借りているので、* で値を取り出して渡す。
            end,
            // image・region は借りたまま渡す。
            image,
            region,
            // seq は u64（Copy）。
            seq,
            shape,
            start,
        } => gradient_log_json(colors, *end, image, region, *seq, *shape, *start),
        // patch_external の行は、長いので別の関数（patch_external_json）に分ける。image・region・source は借りた値（&）のまま渡す。place と seq は Copy なので、* で値を取り出す。
        LogLine::PatchExternal {
            image,
            place,
            region,
            seq,
            source,
        } => patch_external_json(image, *place, region, *seq, source),
        // patch_self の行も別の関数（patch_self_log_json）に分ける。offset は Copy の組なので、* で値を取り出す。
        LogLine::PatchSelf {
            image,
            offset,
            region,
            seq,
        } => patch_self_log_json(image, *offset, region, *seq),
        // 状態の行は、log_line_json が作る。
        // 2 つの関数は、互いを呼び合う。形で分けてあるので、呼ばれた側は必ず自分の腕で終わり、また呼び返すことはない。
        // match は全部の形を書かないとコンパイルできないので、塗る行以外の形も、ここに並べる。
        LogLine::Checkpoint { .. }
        | LogLine::Header { .. }
        | LogLine::Init { .. }
        | LogLine::RegionAdd { .. }
        | LogLine::Rollback { .. }
        | LogLine::Smudge { .. }
        | LogLine::Stroke { .. } => log_line_json(line),
    }
}

#[must_use]
/// project.json の中身を JSON にする。
pub fn project_json(project: &Project) -> Value {
    json!({
        "format": FORMAT_VERSION,
        "project_revision": project.project_revision,
        "last_seq": project.last_seq,
        "image": image_json(&project.image),
        // チェックポイントの一覧と、次の範囲の番号。
        "checkpoints": project.checkpoints.iter().map(checkpoint_json).collect::<Vec<_>>(),
        "next_region": project.next_region,
        // iter().map(関数).collect() は、1 つずつ関数で変えて、新しい Vec に集める。::<Vec<_>> は、集める先の型の指定（_ は中身の型を推論に任せる）。
        "regions": project.regions.iter().map(region_json).collect::<Vec<_>>(),
    })
}

/// project.json の中身を Project にする。
/// # Errors
/// JSON として読めない、必要な項目が無い、知らない形式の版のとき（`Error::Internal`）。
pub fn parse_project(bytes: &[u8]) -> Result<Project, Error> {
    // serde_json::from_slice は、バイト列を JSON の値にする。型を書いた変数 value: Value で、結果の型を決める。
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| Error::Internal(format!("project.json を読めません: {error}")))?;

    // 形式の版は、項目を読む前に確かめる。形式が違えば項目の形も違うので、先に「対応していません」と断る。
    check_format(&value)?;
    project_fields(&value)
}

// 形式が合っているとわかったあとで、項目を Project にする。
fn project_fields(value: &Value) -> Result<Project, Error> {
    // 範囲とチェックポイントを先に読む（次の範囲の番号の確かめに、両方の範囲の一覧を使う）。
    let regions = parse_regions(&value["regions"])?;
    let checkpoints = parse_checkpoints(value)?;
    let next_region = parse_next_region(value, &regions, &checkpoints)?;

    Ok(Project {
        checkpoints,
        // value["名前"] は、JSON の項目を取り出す。無ければ null になる（エラーにはならない）ので、読む関数が確かめる。
        image: parse_image(&value["image"])?,
        last_seq: field_u64(value, "last_seq")?,
        next_region,
        project_revision: field_u64(value, "project_revision")?,
        regions,
    })
}

// 画像の参照 { blob, width, height }。project.json の image と、チェックポイントの image で同じ読み方をする。
fn parse_image(image: &Value) -> Result<ImageRef, Error> {
    let blob = image["blob"]
        .as_str()
        // as_str() は、文字の値なら Some(&str)、そうでなければ None。None を、項目が無いエラーに変える。
        .ok_or_else(|| missing("image.blob"))?
        .to_string();

    Ok(ImageRef {
        blob,
        height: field_u32(image, "height")?,
        width: field_u32(image, "width")?,
    })
}

/// log.ndjson のうち、確定している先頭部分の長さ（バイト）。
/// last_seq より後ろの通し番号の行と、改行で終わらない最後の行は、確定していないので含めない。確定している範囲の通し番号は 1 から1つずつ続き、最後が last_seq と同じでなければならない（欠けたり重なったりしたログには、追記しない）。
/// # Errors
/// 1 行目が JSON として読めない、またはヘッダでも通し番号の行でもないとき、通し番号が続いていないとき、最後の通し番号が last_seq に届かない・違うとき（`Error::Internal`）。2 行目以降の、読めない行・通し番号の無い（または数でない）行は、そこから後ろを未確定として切り捨てる。last_seq まで届いたあとなら Ok、届く前なら、届かないことでエラーになる。
pub fn confirmed_log_len(bytes: &[u8], last_seq: u64) -> Result<usize, Error> {
    // index は、行の番号（0 から）。enumerate() は、要素に番号を付けて取り出す。1 行目（0）だけが、ヘッダでよい。
    // len は残すバイト数、last は確定済みの最後の通し番号（まだ無ければ 0）。split_inclusive は、区切り（改行）を行の末尾に含めたまま、バイト列を行ごとに分ける。|byte| *byte == b'\n' は、改行かどうかを調べるクロージャ。
    let mut len = 0;
    let mut last = 0;
    for (index, chunk) in bytes.split_inclusive(|byte| *byte == b'\n').enumerate() {
        // 改行で終わらない行（書き途中）で止める。
        if !chunk.ends_with(b"\n") {
            break;
        }
        // seq は、この行の通し番号（1 行目のヘッダには無いので Option。ヘッダなら None）。
        // match は、Ok か Err かで分ける。2 行目以降（index > 0）で読めない行は、ここから後ろを未確定として切り捨てる（break）。確定範囲の途中なら、あとの ensure_reaches が、last_seq に届かないエラーにする。1 行目（ヘッダ）が読めないときは、切らずにエラー。Err(_) の _ は、中身を使わない印。
        let seq = match line_seq(chunk, index == 0) {
            Ok(seq) => seq,
            Err(_) if index > 0 => break,
            Err(error) => return Err(error),
        };
        // last_seq より後ろの行が最初に出たところで止める。それより後ろは、有効な行に見えても、全部捨てる。is_some_and は、Some のときだけ条件を調べる。
        if seq.is_some_and(|seq| seq > last_seq) {
            break;
        }
        // 通し番号のある行は、前の番号の次でなければならない。通し番号の無い行（1 行目のヘッダ）は、確定済みとして残す。
        if let Some(seq) = seq {
            ensure_next(last, seq)?;
            last = seq;
        }
        len += chunk.len();
    }
    // 最後の通し番号が last_seq まで届いているか（ログが短すぎて、確定した操作が欠けていないか）を確かめる。
    ensure_reaches(last, last_seq)?;
    Ok(len)
}

// 1行の JSON から、通し番号（"seq"）を取り出す。JSON として読めなければ内部エラー。通し番号が無い（または数でない）のは、first（1 行目）で type が header のときだけ許して None を返す。それ以外は、壊れた行なので内部エラー（確定した範囲の行を、黙って残さない）。
fn line_seq(line: &[u8], first: bool) -> Result<Option<u64>, Error> {
    let value: Value = serde_json::from_slice(line)
        .map_err(|error| Error::Internal(format!("log.ndjson の行を読めません: {error}")))?;
    match value["seq"].as_u64() {
        Some(seq) => Ok(Some(seq)),
        None if first && value["type"] == "header" => Ok(None),
        None => Err(Error::Internal(
            "log.ndjson の行に通し番号がありません（1 行目のヘッダだけは、無くてよい）".to_string(),
        )),
    }
}

// seq が last の次（last + 1）か。checked_add は、あふれたら None を返す足し算。違えば、欠けているか重なっているので、内部エラー。
fn ensure_next(last: u64, seq: u64) -> Result<(), Error> {
    if last.checked_add(1) != Some(seq) {
        return Err(Error::Internal(format!(
            "log.ndjson の通し番号が続いていません（{last} の次が {seq}）"
        )));
    }
    Ok(())
}

// 確定範囲の最後の通し番号が、project.json の last_seq と同じか。
fn ensure_reaches(last: u64, last_seq: u64) -> Result<(), Error> {
    if last != last_seq {
        return Err(Error::Internal(format!(
            "log.ndjson の最後の通し番号 {last} が project.json の last_seq {last_seq} と合いません"
        )));
    }
    Ok(())
}

fn check_format(value: &Value) -> Result<(), Error> {
    let format = field_u64(value, "format")?;
    if format != u64::from(FORMAT_VERSION) {
        return Err(Error::Internal(format!(
            "project.json の形式 {format} には対応していません（対応は {FORMAT_VERSION}）"
        )));
    }
    Ok(())
}

// u32 の項目。|_| は、エラーの中身を使わないクロージャ。
fn field_u32(value: &Value, name: &str) -> Result<u32, Error> {
    let number = field_u64(value, name)?;
    u32::try_from(number).map_err(|_| missing(name))
}

// u64 の項目。as_u64() は、整数のときだけ Some。
fn field_u64(value: &Value, name: &str) -> Result<u64, Error> {
    value[name].as_u64().ok_or_else(|| missing(name))
}

// 範囲の一覧（regions の項目）。無ければ空（範囲を持たない project.json）。あるのに配列でなければ壊れている。
// 古い project.json（regions が無い）も読めるように、無いときは空にする。project.json の regions と、チェックポイントの regions で、同じ読み方をする。
fn parse_regions(list: &Value) -> Result<Vec<Region>, Error> {
    // null は、JSON の「値が無い」。
    if list.is_null() {
        return Ok(Vec::new());
    }
    // as_array は、配列なら Some、そうでなければ None。ok_or_else は、None を、関数が作る Err に変える。|| は、引数の無いクロージャ。
    let items = list.as_array().ok_or_else(|| missing("regions"))?;
    // collect は、Result の並びを、Result<Vec<_>, _> にまとめる（途中で Err があれば、最初の Err を返す）。
    // 項目を 1 つずつ範囲にして、Vec にまとめる（1 つでも壊れていれば、その Err）。
    let regions = items
        .iter()
        .map(parse_region)
        .collect::<Result<Vec<_>, _>>()?;

    // 範囲の id は重ならない（region add は、新しい id を連番で作る）。重なる project.json は壊れているので断る。
    // 同じ id の範囲があれば、
    if has_duplicate_id(&regions) {
        // 壊れた project.json として断る。
        return Err(missing("regions[].id（重ならない名前）"));
    }

    // 読めた範囲を、成功として返す。
    Ok(regions)
}

// チェックポイントの一覧。無ければ空（チェックポイントを持たない古い project.json も読める）。あるのに配列でなければ壊れている。
// id は cp-数字の形で、重ならない。重なる・形が違う project.json は壊れているので断る（id は .paint/diffs/ の名前にも使う）。
fn parse_checkpoints(value: &Value) -> Result<Vec<Checkpoint>, Error> {
    // 項目を取り出す。無ければ null（落ちない）。
    let list = &value["checkpoints"];
    // 項目が無い古い project.json は、チェックポイントなし（空の Vec）として読む。
    if list.is_null() {
        return Ok(Vec::new());
    }
    // 配列でなければ壊れている。as_array と ok_or_else は parse_regions で説明済み。
    let items = list.as_array().ok_or_else(|| missing("checkpoints"))?;
    // 1 つずつ Checkpoint にして集める（1 つでも壊れていれば、その Err）。parse_regions と同じ形。
    let checkpoints = items
        .iter()
        .map(parse_checkpoint)
        .collect::<Result<Vec<_>, _>>()?;
    // 同じ番号が 2 つあれば、どちらを戻すか決められない。BTreeSet は、重ならない値の集まりで、insert は新しい値のときだけ true。
    // 文字ではなく番号（checkpoint_number）で見る。cp-1 と cp-0001 は、書き方が違っても同じ番号なので重なり。
    let mut seen = BTreeSet::new();
    // all は、全部が新しい番号のときだけ true。! で反転して、重なりがあれば断る（has_duplicate_id と同じ考え方）。
    if !checkpoints
        .iter()
        .all(|checkpoint| seen.insert(checkpoint_number(&checkpoint.id)))
    {
        return Err(missing("checkpoints[].id（重ならない番号）"));
    }

    // 読めたチェックポイントを、成功として返す。
    Ok(checkpoints)
}

// チェックポイント 1 つ分。regions は、必ず配列で持つ（無いと、戻したときに範囲が消えてしまう）。
fn parse_checkpoint(item: &Value) -> Result<Checkpoint, Error> {
    // filter は、条件に合わない値を None にする。id は cp-数字の形だけ。
    // as_str は、文字なら Some（parse_image で説明済み）。filter の中の is_some は、番号を取り出せたか（cp- と数字だけか）。
    let id = item["id"]
        .as_str()
        .filter(|id| checkpoint_number(id).is_some())
        .ok_or_else(|| missing("checkpoints[].id（cp-数字）"))?
        .to_string();
    // is_array は、配列か。範囲の一覧が無いチェックポイントは、戻したときに範囲が消えるので断る。
    if !item["regions"].is_array() {
        return Err(missing("checkpoints[].regions"));
    }

    // 項目を 1 つずつ読む。name と restored_from は、付けていなければ None（optional_string）。
    Ok(Checkpoint {
        id,
        image: parse_image(&item["image"])?,
        name: optional_string(item, "name")?,
        project_revision: field_u64(item, "project_revision")?,
        regions: parse_regions(&item["regions"])?,
        restored_from: optional_string(item, "restored_from")?,
        seq: field_u64(item, "seq")?,
    })
}

// 文字の項目。null か無ければ None（付けていない）。文字以外なら壊れている。
fn optional_string(value: &Value, name: &str) -> Result<Option<String>, Error> {
    let field = &value[name];
    // null か無ければ、付けていない（None）。
    if field.is_null() {
        return Ok(None);
    }

    // 文字なら Some(String)。map は Some のときだけ中身を変える。文字以外（数など）なら ok_or_else の Err で、壊れている。
    field
        .as_str()
        .map(|text| Some(text.to_string()))
        .ok_or_else(|| missing(name))
}

// 次の範囲の番号。使われた番号（project.json とチェックポイントの範囲の、いちばん大きい番号）より大きくなければならない（小さいと、戻した範囲と新しい範囲の id が重なる）。
// 項目が無い古い project.json は、使われた番号の最大に 1 を足した値にする。
fn parse_next_region(
    value: &Value,
    regions: &[Region],
    checkpoints: &[Checkpoint],
) -> Result<u64, Error> {
    // chain は、並びのうしろに別の並びをつなぐ。flat_map は、各チェックポイントの範囲の並びを、ひと続きにする。
    // 範囲の番号（r の後ろ）の最大。filter_map は、番号を取り出せた（Some）ものだけ残す。max は最大（空なら None）で、unwrap_or(0) は、1 つも無ければ 0。
    let largest = regions
        .iter()
        .chain(
            checkpoints
                .iter()
                .flat_map(|checkpoint| &checkpoint.regions),
        )
        .filter_map(|region| region_number(&region.id))
        .max()
        .unwrap_or(0);
    // 項目が無い古い project.json は、最大に 1 を足す（checked_add は、あふれたら None）。
    if value["next_region"].is_null() {
        return largest.checked_add(1).ok_or_else(|| missing("next_region"));
    }
    // あるなら、整数でなければならない（field_u64）。使われた番号以下なら、戻した範囲と新しい範囲の id が重なりうるので、壊れた project.json として断る。
    let next = field_u64(value, "next_region")?;
    if next <= largest {
        return Err(missing("next_region（使われた範囲の番号より大きい数）"));
    }

    Ok(next)
}

// 同じ id の範囲が 2 つ以上あるか。
fn has_duplicate_id(regions: &[Region]) -> bool {
    // BTreeSet は、重ならない値の集まり。insert は、新しい値なら true、すでにあれば false を返す。
    // これまでに見た id の集まり。mut は、あとで足すので書き換えられる変数。
    let mut seen = BTreeSet::new();

    // all は、全部が true のときだけ true（1 つでも false なら、そこで止まる）。全部が新しい id でなければ、重なりがある。! で反転。
    // 重なった id が 1 つでもあれば true（all は、全部が新しいときだけ true）。
    !regions.iter().all(|region| seen.insert(&region.id))
}

// 範囲 1 つ分（id・feather・polygon）。
// 1 つの項目から、id・feather・polygon を取り出す。1 つでも欠ければ、壊れた project.json として Err。
fn parse_region(region: &Value) -> Result<Region, Error> {
    // as_str は、文字なら Some(&str)。to_string() で、持ち主のある String にする。
    let id = region["id"]
        .as_str()
        .ok_or_else(|| missing("regions[].id"))?
        .to_string();
    // as_f64 は、数なら Some(f64)。整数で書かれていても読める。
    let feather = region["feather"]
        .as_f64()
        .ok_or_else(|| missing("regions[].feather"))?;
    // 配列の各要素を parse_point で点にして、Vec<Point> に集める。
    let polygon = region["polygon"]
        .as_array()
        .ok_or_else(|| missing("regions[].polygon"))?
        .iter()
        .map(parse_point)
        // ::<Result<Vec<Point>, Error>> は、集める先の型の指定。点が 1 つでも壊れていれば、Err。
        .collect::<Result<Vec<Point>, Error>>()?;

    // region add が確かめて書いた範囲は、id が空でなく、feather が 0 以上 MAX_FEATHER 以下の数で、点が 3 つ以上。これを外れた project.json は、壊れているので読み込みの段階で断る（内部エラー、終了コード1）。
    // is_empty は、文字が 1 つも無いか。空の id は、region の名前として使えない。
    // id が空文字なら、
    if id.is_empty() {
        // 壊れた project.json として断る。
        return Err(missing("regions[].id（空でない文字）"));
    }
    // 0.0..=MAX_FEATHER は、0 から MAX_FEATHER まで（含む）の範囲（region add が受け付ける上限）。contains は、範囲の中か。NaN・負の数・無限大・上限を超える数は、範囲の外になる。
    // feather が範囲の外（負・NaN・無限大・上限超え）なら、
    if !(0.0..=MAX_FEATHER).contains(&feather) {
        // 壊れた project.json として断る。format! は、文に値を埋める。
        return Err(missing(&format!(
            "regions[].feather（0 以上 {MAX_FEATHER} 以下の数）"
        )));
    }
    // len() は、並びの要素の数。
    if polygon.len() < 3 {
        return Err(missing("regions[].polygon（3 点以上）"));
    }
    // フィールドと同じ名前の変数があるときは、feather, と名前だけで書ける（省略記法）。
    Ok(Region {
        feather,
        id,
        polygon,
    })
}

// 点 [x, y]。数が 2 つの並びだけ受け付ける。
// [x, y] の 2 つの数だけを点として読む。
fn parse_point(point: &Value) -> Result<Point, Error> {
    // Option の map は、Some のときだけ中身を変える。Vec::as_slice は、Vec を借りたスライス（&[Value]）にする関数。
    let coords = point.as_array().map(Vec::as_slice);
    // [x, y] は、ちょうど 2 つの要素のスライスにだけ合うパターン。数が違えば合わない。
    if let Some([x, y]) = coords
        // if let を && でつなぐ（let チェーン）。両方が数のときだけ中に入る。
        && let (Some(x), Some(y)) = (x.as_f64(), y.as_f64())
    {
        // (x, y) は 2 つの値の組（タプル）。Point と同じ形。
        return Ok((x, y));
    }
    // ここまで来たら、点の形が違う。
    Err(missing("regions[].polygon の点"))
}

// fill の行。format_color は、小文字の #rrggbbaa の文字にする。
fn fill_log_json(color: Rgba, image: &ImageRef, region: &str, seq: u64) -> Value {
    json!({
        "type": "op",
        "seq": seq,
        "op": "fill",
        "region": region,
        "color": format_color(color),
        "image": image_json(image),
    })
}

// filter の行。範囲を使うときは region に id、全体のときは all に true を書く（どちらか 1 つだけ）。
fn filter_log_json(
    image: &ImageRef,
    name: FilterName,
    scope: &Scope,
    seq: u64,
    strength: u32,
) -> Value {
    let mut line = json!({
        "type": "op",
        "seq": seq,
        "op": "filter",
        "name": name.name(),
        "strength": strength,
        "image": image_json(image),
    });
    match scope {
        Scope::All => line["all"] = json!(true),
        Scope::Region(id) => line["region"] = json!(id),
    }

    line
}

// region_add の行。範囲の JSON は、project.json と同じ形（region_json）にする。
// fn は関数の定義。&Region は借りた範囲、seq は通し番号（u64 の数）。-> Value は、JSON の値を返すという意味。
fn region_add_log_json(region: &Region, seq: u64) -> Value {
    // json!({ ... }) は、JSON を書いたとおりに作るマクロ。最後の式なので、`;` を付けずに、そのまま返す。
    json!({
        // "名前": 値 の並びがそのまま JSON のキーと値になる。op の行は、先頭の "type" が "op"。
        "type": "op",
        // seq は変数。名前をそのまま値に書ける（借りた値でも書ける）。
        "seq": seq,
        // 文字の値は、そのまま JSON の文字になる。
        "op": "region_add",
        // region_json(region) は、関数を呼んで JSON の値を作る。project.json の regions と同じ形になる。
        "region": region_json(region),
    })
}

// header の行。先頭に 1 行だけ書く、形式の版・アプリの版・入力画像のハッシュ。
// &str は借りた文字（読むだけ）。u32 は 32 ビットの正の整数。format はここでは数の値そのもので、借りていない。
fn header_log_json(app_version: &str, format: u32, input_blake3: &str) -> Value {
    // json!({ ... }) は region_add_log_json と同じ。最後の式なので、そのまま返す。キーの順は、出力では名前の順にそろう。
    json!({
        // header の行は "type" が "header"（op の行と区別する印）。
        "type": "header",
        // 変数 format の値（数）が、そのまま JSON の数になる。
        "format": format,
        // 借りた文字（&str）も、そのまま JSON の文字になる。
        "app_version": app_version,
        // 入力画像のハッシュ（BLAKE3）の文字。
        "input_blake3": input_blake3,
    })
}

// init の行。
// json!({ ... }) は、JSON を書いたとおりに作る。値は、借りた image や seq をそのまま書ける。
fn init_log_json(image: &ImageRef, seq: u64) -> Value {
    json!({
        "type": "op",
        "seq": seq,
        "op": "init",
        "image": image_json(image),
    })
}

// stroke の行。points は [x, y] の配列の配列、widths は数の配列。
fn stroke_log_json(
    color: Rgba,
    feather: f64,
    image: &ImageRef,
    // &[Point] は、Point の並びを借りたもの。Vec<Point> からも渡せる。widths の &[f64] も同じ。
    points: &[Point],
    seq: u64,
    widths: &[f64],
) -> Value {
    json!({
        "type": "op",
        "seq": seq,
        "op": "stroke",
        // 点を [x, y] の JSON の配列にして集める（commands.rs の stroke_line と同じ）。
        "points": points.iter().map(|point| json!([point.0, point.1])).collect::<Vec<_>>(),
        // 借りた並び（&[f64]）も、そのまま JSON の配列になる。
        "widths": widths,
        // 色は、小文字 8 桁の #rrggbbaa の文にする。
        "color": format_color(color),
        "feather": feather,
        "image": image_json(image),
    })
}

// stroke・smudge の行に、範囲の id を足す。省いたとき（None）は、何も足さない（古い paint が読める、今までと同じ行）。
fn with_region(mut line: Value, region: Option<&str>) -> Value {
    if let Some(id) = region {
        line["region"] = json!(id);
    }

    line
}

// smudge の行。points は [x, y] の配列の配列、width は筆の直径、strength は運ぶ色の残りやすさ。
// 引数は名前順。引数が多いので、1 行に 1 つずつ並べる（説明済み）。&ImageRef と &[Point] は、借りて読むだけ。戻り値は JSON の値（Value）。
fn smudge_log_json(
    image: &ImageRef,
    points: &[Point],
    seq: u64,
    strength: f64,
    width: f64,
) -> Value {
    // json!({ ... }) は、JSON の値を作るマクロ（説明済み）。
    json!({
        "type": "op",
        "seq": seq,
        "op": "smudge",
        // points.iter().map(|point| json!([point.0, point.1])).collect::<Vec<_>>() は、点を 1 つずつ [x, y] の JSON にして、Vec に集める。::<Vec<_>> は集め先の型の指定（説明済み）。.0 と .1 は、組の 1 つ目と 2 つ目。
        "points": points.iter().map(|point| json!([point.0, point.1])).collect::<Vec<_>>(),
        "width": width,
        "strength": strength,
        "image": image_json(image),
    })
}

// clone の行。source と dest は [x, y]、rotate は度、flip は none・horizontal・vertical（rotate と flip は常に書く）。
// 引数は名前順。引数が多いので、1 行に 1 つずつ並べる（説明済み）。
fn clone_log_json(
    // Point は (f64, f64) の組。Copy なので、借りずに値で受け取る。
    dest: Point,
    // Flip も Copy の enum なので、値で受け取る。
    flip: Flip,
    // &ImageRef は、借りた参照（stroke_log_json と同じ）。
    image: &ImageRef,
    // &str は、文字列を借りた参照。
    region: &str,
    // rotate は度（小数）。
    rotate: f64,
    seq: u64,
    source: Point,
) -> Value {
    // json!({ ... }) は、JSON を書いたとおりに作る（説明済み）。最後の式なので、そのまま返す。
    json!({
        "type": "op",
        "seq": seq,
        "op": "clone",
        "region": region,
        // 組の .0 と .1 を [x, y] の配列にする（説明済み）。
        "source": [source.0, source.1],
        "dest": [dest.0, dest.1],
        "rotate": rotate,
        // flip_name で、Flip を文字にする。rotate と flip は、常に書く。
        "flip": flip_name(flip),
        // image_json は、ImageRef を JSON にする関数（説明済み）。
        "image": image_json(image),
    })
}

// gradient の行。colors は小文字 8 桁の色の配列、start と end は [x, y]、shape は linear か radial。
// 引数が多いので、1 行に 1 つずつ並べる（cargo fmt がそう整える）。
fn gradient_log_json(
    // &[Rgba] は、Rgba の並びを借りたスライス（説明済み）。
    colors: &[Rgba],
    // Point は (f64, f64) の組。Copy なので借りずに値で受け取る。
    end: Point,
    image: &ImageRef,
    region: &str,
    seq: u64,
    // Shape は、Linear か Radial の列挙。Copy なので値で受け取る。
    shape: Shape,
    start: Point,
) -> Value {
    // json!({ ... }) は、JSON を書いたとおりに作る（説明済み）。最後の式なので、そのまま返す。
    json!({
        // op の行の印と通し番号は、fill の行と同じ。
        "type": "op",
        "seq": seq,
        // 操作の名前。
        "op": "gradient",
        "region": region,
        // colors.iter() は 1 つずつ借りて出す。.map(|color| ...) の color は &Rgba で、*color で値を取り出して format_color で "#rrggbbaa" の文字にする。
        // .collect::<Vec<_>>() は、集め先を Vec と書く（_ は、中の型を Rust に決めさせる）。Vec<String> は JSON の配列になる。
        "colors": colors.iter().map(|color| format_color(*color)).collect::<Vec<_>>(),
        // shape_name は Shape を "linear" か "radial" の文字にする。
        "shape": shape_name(shape),
        // [a, b] の配列は JSON の配列になる。組の .0 と .1 は、1 つ目と 2 つ目の値。
        "start": [start.0, start.1],
        "end": [end.0, end.1],
        // image_json は、画像の参照（blob の名前・幅・高さ）を JSON にする関数。
        "image": image_json(image),
    })
}

// patch_self の行。offset は組なので、JSON の配列 [dx, dy] にする。
fn patch_self_log_json(image: &ImageRef, offset: (i32, i32), region: &str, seq: u64) -> Value {
    json!({
        "type": "op",
        "seq": seq,
        // ログの op の名前。リプレイ（apply）が、この名前で操作を見分ける。
        "op": "patch_self",
        "region": region,
        "offset": [offset.0, offset.1],
        "image": image_json(image),
    })
}

// checkpoint の行。名前は付けなければ null。画像は、そのとき残した画像（リプレイで同じ画像になったかを確かめる）。
// match の中に json! を書くと log_line_json が長くなりすぎる（clippy の too_many_lines）ので、別の関数にした。
fn checkpoint_log_json(id: &str, image: &ImageRef, name: Option<&str>, seq: u64) -> Value {
    json!({
        "type": "op",
        "seq": seq,
        "op": "checkpoint",
        "id": id,
        "name": name,
        "image": image_json(image),
    })
}

// rollback の行。id は戻した状態に付けた新しい id、restored_from は戻し元のチェックポイントの id、image は戻した画像（リプレイで同じ画像になったかを確かめる）。
fn rollback_log_json(id: &str, image: &ImageRef, restored_from: &str, seq: u64) -> Value {
    json!({
        "type": "op",
        "seq": seq,
        "op": "rollback",
        "id": id,
        "restored_from": restored_from,
        "image": image_json(image),
    })
}

// チェックポイント 1 つ分の JSON。名前と戻し元は、無ければ null。画像と範囲は、残した時点のもの。
fn checkpoint_json(checkpoint: &Checkpoint) -> Value {
    json!({
        "id": checkpoint.id,
        "name": checkpoint.name,
        "image": image_json(&checkpoint.image),
        "project_revision": checkpoint.project_revision,
        "regions": checkpoint.regions.iter().map(region_json).collect::<Vec<_>>(),
        "restored_from": checkpoint.restored_from,
        "seq": checkpoint.seq,
    })
}

// 範囲 1 つ分の JSON。多角形は [x, y] の並び。ログと project.json の両方で同じ形にする。
// ログ（region_add の行）と project.json の両方で、同じ関数を使う。
fn region_json(region: &Region) -> Value {
    json!({
        "id": region.id,
        // point.0 と point.1 は、組（タプル）の 1 つめと 2 つめ。json!([ ... ]) は、JSON の配列を作る。
        "polygon": region.polygon.iter().map(|point| json!([point.0, point.1])).collect::<Vec<_>>(),
        "feather": region.feather,
    })
}

// patch_external の行。source は、外部の画像の blob・幅・高さ（image と同じ形）。place は [x, y, w, h]。借りた値は、そのまま json! に渡せる。
// match の中に json! を書くと log_line_json が長くなりすぎる（clippy の too_many_lines）ので、別の関数にした。
fn patch_external_json(
    image: &ImageRef,
    place: Place,
    // 借りた文字。String を借りた &String は、&str として渡せる。
    region: &str,
    seq: u64,
    source: &ImageRef,
) -> Value {
    json!({
        "type": "op",
        "seq": seq,
        "op": "patch_external",
        "region": region,
        "source": image_json(source),
        // 貼る長方形は [x, y, w, h] の配列。x, y は負の値もある。
        "place": [place.x, place.y, place.w, place.h],
        "image": image_json(image),
    })
}

// 画像の参照（blob の名前・幅・高さ）の JSON。ログと project.json の両方で同じ形にする。
fn image_json(image: &ImageRef) -> Value {
    json!({
        "blob": image.blob,
        "width": image.width,
        "height": image.height,
    })
}

// 項目が無い、または型が違うときのエラー。
fn missing(name: &str) -> Error {
    Error::Internal(format!(
        "project.json に {name} がありません（または壊れています）"
    ))
}

#[cfg(test)]
mod tests {
    // テストでは、作った JSON と、書いたとおりの json! を比べる。
    use super::{confirmed_log_len, log_line_json, parse_project, project_json};
    use paint_usecase::error::Error;
    use paint_usecase::filter::{FilterName, Scope};
    // テストでも Region を使う。
    use paint_usecase::store::{Checkpoint, ImageRef, LogLine, Project, Region};
    // Place と Shape を { } でまとめて取り込む（Shape は gradient のテストで使う）。
    // テストで使う Flip を足した。
    use paint_usecase::{Flip, Place, Shape};
    use serde_json::{Value, json};

    fn image() -> ImageRef {
        ImageRef {
            blob: "abc".to_string(),
            height: 3,
            width: 2,
        }
    }

    #[test]
    fn ヘッダの行は形式とアプリの版と入力のハッシュを持つ() {
        let line = LogLine::Header {
            app_version: "0.1.0".to_string(),
            format: 1,
            input_blake3: "abc".to_string(),
        };

        // value は、serde_json の Value（JSON の値）。
        let value = log_line_json(&line);

        assert_eq!(
            value,
            json!({"type": "header", "format": 1, "app_version": "0.1.0", "input_blake3": "abc"})
        );
    }

    #[test]
    fn 操作の行は通し番号と画像の参照を持つ() {
        let line = LogLine::Init {
            image: image(),
            seq: 1,
        };

        let value = log_line_json(&line);

        assert_eq!(
            value,
            json!({
                "type": "op", "seq": 1, "op": "init",
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        );
    }

    #[test]
    fn プロジェクトは版と通し番号と画像の参照と範囲の一覧を持つ() {
        let project = Project {
            checkpoints: Vec::new(),
            image: image(),
            last_seq: 1,
            next_region: 1,
            project_revision: 1,
            regions: Vec::new(),
        };

        let value = project_json(&project);

        assert_eq!(
            value,
            json!({
                "format": 1, "project_revision": 1, "last_seq": 1,
                "image": {"blob": "abc", "width": 2, "height": 3},
                "regions": [], "checkpoints": [], "next_region": 1
            })
        );
    }

    // テストで使う Project の見本。
    fn sample_project() -> Project {
        Project {
            checkpoints: Vec::new(),
            image: image(),
            last_seq: 7,
            next_region: 1,
            project_revision: 3,
            regions: Vec::new(),
        }
    }

    #[test]
    fn 書いたプロジェクトはそのまま読み戻せる() {
        let project = sample_project();
        let bytes = project_json(&project).to_string();

        let parsed = parse_project(bytes.as_bytes());

        assert_eq!(parsed, Ok(project));
    }

    #[test]
    fn json_でない中身は内部エラーになる() {
        let result = parse_project(b"not json");

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    fn 項目が欠けていれば内部エラーになる() {
        let mut value = project_json(&sample_project());
        // as_object_mut() は、JSON のオブジェクトを書き換えられる形で借りる。remove で項目を消す。
        value
            .as_object_mut()
            .expect("オブジェクト")
            .remove("last_seq");

        let result = parse_project(value.to_string().as_bytes());

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    // br#"..."# は、バイト列の生の文字列（中の " をそのまま書ける）。image が無くても、形式が先に見られる。
    fn 形式2でimageが無いjsonは形式2には対応していませんになる() {
        let result = parse_project(br#"{"format": 2}"#);

        assert!(
            matches!(&result, Err(Error::Internal(m)) if m.contains("形式 2 には対応していません"))
        );
    }

    #[test]
    fn 知らない形式の版は内部エラーになる() {
        let mut value = project_json(&sample_project());
        // value["名前"] = 値 で、項目を書き換える。
        value["format"] = json!(99);

        let result = parse_project(value.to_string().as_bytes());

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    // b"..." は、バイト列の文字列。\" は、中の " をそのまま書くための書き方。
    fn 確定済みの行だけなら全部を残す() {
        let log = b"{\"type\":\"header\"}\n{\"seq\":1}\n{\"seq\":2}\n";

        assert_eq!(confirmed_log_len(log, 2), Ok(log.len()));
    }

    #[test]
    fn last_seq_より後ろの通し番号の行はそこから先を全部切る() {
        let log = b"{\"type\":\"header\"}\n{\"seq\":1}\n{\"seq\":2}\n{\"seq\":3}\n";

        assert_eq!(
            confirmed_log_len(log, 1),
            Ok(b"{\"type\":\"header\"}\n{\"seq\":1}\n".len())
        );
        assert_eq!(
            confirmed_log_len(log, 0),
            Ok(b"{\"type\":\"header\"}\n".len())
        );
    }

    #[test]
    fn 改行で終わらない最後の行は確定していないので切る() {
        let log = b"{\"seq\":1}\n{\"seq\":2";

        assert_eq!(confirmed_log_len(log, 1), Ok(b"{\"seq\":1}\n".len()));
    }

    #[test]
    fn 空のログは長さ0() {
        assert_eq!(confirmed_log_len(b"", 0), Ok(0));
    }

    #[test]
    fn 確定している範囲の壊れた行は内部エラーになる() {
        let result = confirmed_log_len(b"{\"seq\":1}\nnot json\n", 2);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    // 2 行目の {"x":1} には通し番号が無い。その行で切るので、last_seq の 1 に届かず、内部エラー。
    fn 確定している範囲の2行目以降に通し番号が無ければ内部エラーになる() {
        let log = b"{\"type\":\"header\"}\n{\"x\":1}\n{\"seq\":1}\n";

        let result = confirmed_log_len(log, 1);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    // 文字の "2" は数ではない。その行で切るので、last_seq の 2 に届かず、内部エラー。
    fn 通し番号が数でない行は内部エラーになる() {
        let log = b"{\"type\":\"header\"}\n{\"seq\":1}\n{\"seq\":\"2\"}\n{\"seq\":2}\n";

        let result = confirmed_log_len(log, 2);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    // 1 行目は、ヘッダか通し番号の行のどちらかでなければならない。
    fn 先頭の行がヘッダでも通し番号の行でもなければ内部エラーになる() {
        let result = confirmed_log_len(b"{\"x\":1}\n{\"seq\":1}\n", 1);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    // type が header でも、許すのは 1 行目だけ。
    fn ヘッダが2行目にあっても通し番号が無ければ内部エラーになる() {
        let log = b"{\"seq\":1}\n{\"type\":\"header\"}\n{\"seq\":2}\n";

        let result = confirmed_log_len(log, 2);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    // 改行で終わる壊れた行（JSON でない・通し番号が無い・数でない）が、last_seq まで届いたあとにあるときは、未確定の行として切る。長さ 10 は、1 行目 {"seq":1} と改行の分。
    fn 確定範囲に届いたあとの改行で終わる壊れた行は内部エラーにせず切る() {
        for broken in ["壊れ\n", "not json\n", "{\"x\":1}\n", "{\"seq\":\"2\"}\n"] {
            let log = format!("{{\"type\":\"header\"}}\n{{\"seq\":1}}\n{broken}");

            assert_eq!(
                confirmed_log_len(log.as_bytes(), 1),
                Ok(b"{\"type\":\"header\"}\n{\"seq\":1}\n".len()),
                "{broken}"
            );
        }
        assert_eq!(
            confirmed_log_len("{\"seq\":1}\n壊れ\n".as_bytes(), 1),
            Ok(10)
        );
    }

    #[test]
    // 1 行目はヘッダなので、読めないなら、last_seq が 0 でも切らずにエラー（ログ全体を消さない）。
    fn 先頭の行が壊れていれば確定した操作が無くても内部エラーになる() {
        let result = confirmed_log_len(b"not json\n", 0);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    fn 確定していない行より後ろの壊れた行は読まずに切る() {
        let log = b"{\"seq\":1}\n{\"seq\":2}\nnot json\n";

        assert_eq!(confirmed_log_len(log, 1), Ok(b"{\"seq\":1}\n".len()));
    }

    #[test]
    // 1 の次が 3（2 が欠けている）。
    fn 通し番号が欠けているログは内部エラーになる() {
        let result = confirmed_log_len(b"{\"seq\":1}\n{\"seq\":3}\n", 3);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    // 1 が2回ある。
    fn 通し番号が重なっているログは内部エラーになる() {
        let result = confirmed_log_len(b"{\"seq\":1}\n{\"seq\":1}\n", 1);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    // 先頭の操作が 2（1 が欠けている）。
    fn 通し番号が1から始まらないログは内部エラーになる() {
        let result = confirmed_log_len(b"{\"seq\":2}\n", 2);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    // ログは 1 までしか無いのに、project.json は 2 まで確定したと言っている（ログの後ろが失われている）。
    fn 最後の通し番号が_last_seq_に届かないログは内部エラーになる() {
        let result = confirmed_log_len(b"{\"type\":\"header\"}\n{\"seq\":1}\n", 2);

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    fn region() -> Region {
        Region {
            feather: 1.5,
            id: "r1".to_string(),
            polygon: vec![(1.0, 2.0), (30.5, 2.0), (30.5, 9.25)],
        }
    }

    #[test]
    fn region_add_の行は通し番号と範囲の全部を持つ() {
        let line = LogLine::RegionAdd {
            region: region(),
            seq: 5,
        };

        let value = log_line_json(&line);

        assert_eq!(
            value,
            json!({
                "type": "op", "seq": 5, "op": "region_add",
                "region": {
                    "id": "r1", "feather": 1.5,
                    "polygon": [[1.0, 2.0], [30.5, 2.0], [30.5, 9.25]]
                }
            })
        );
    }

    #[test]
    fn filter_の行は仕上げの名前と強さと範囲か全体と結果の画像と通し番号を持つ() {
        let line = |scope| LogLine::Filter {
            image: image(),
            name: FilterName::Hdr,
            scope,
            seq: 7,
            strength: 60,
        };

        let region = log_line_json(&line(Scope::Region("r2".to_string())));
        let all = log_line_json(&line(Scope::All));

        let expected = |scope: (&str, Value)| {
            json!({
                "type": "op", "seq": 7, "op": "filter",
                "name": "hdr", "strength": 60,
                scope.0: scope.1,
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        };
        assert_eq!(region, expected(("region", json!("r2"))));
        assert_eq!(all, expected(("all", json!(true))));
    }

    #[test]
    fn fill_の行は範囲と小文字8桁の色と結果の画像と通し番号を持つ() {
        let line = LogLine::Fill {
            color: [255, 0, 171, 128],
            image: image(),
            region: "r2".to_string(),
            seq: 6,
        };

        let value = log_line_json(&line);

        assert_eq!(
            value,
            json!({
                "type": "op", "seq": 6, "op": "fill",
                "region": "r2", "color": "#ff00ab80",
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        );
    }

    // #[test] は、テストの関数の印。関数の名前は日本語で書く（決まり）。
    #[test]
    // clone のログの行を JSON にすると、範囲・元・先・回転・反転・画像・通し番号が出るか。
    fn clone_の行は範囲と元と先と回転と反転と結果の画像と通し番号を持つ() {
        // LogLine::Clone { ... } は、列挙の形を値にする。
        let line = LogLine::Clone {
            // 点は (x, y) の組。
            dest: (7.0, 3.25),
            // Flip::Horizontal は、enum の形を :: で指す書き方。
            flip: Flip::Horizontal,
            // image() は、ImageRef を作るテストの補助。
            image: image(),
            region: "r2".to_string(),
            rotate: 0.0,
            seq: 6,
            source: (0.5, -2.0),
        };

        // & で借りて渡す。戻り値は JSON の値（Value）。
        let value = log_line_json(&line);

        assert_eq!(
            value,
            // 期待する JSON を、json! で書いたとおりに作る。
            json!({
                "type": "op", "seq": 6, "op": "clone", "region": "r2",
                "source": [0.5, -2.0], "dest": [7.0, 3.25],
                // rotate が 0.0 でも、flip が none でも、常に書く。
                "rotate": 0.0, "flip": "horizontal",
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        );
    }

    #[test]
    fn gradient_の行は範囲と小文字8桁の色の並びと形と始まりと終わりと結果の画像と通し番号を持つ() {
        // LogLine::Gradient { ... } は、列挙の形を値にする。vec![ ... ] は Vec を作る。[255, 0, 171, 128] は Rgba（4 つの数）。
        let line = LogLine::Gradient {
            colors: vec![[255, 0, 171, 128], [0, 0, 255, 255]],
            // (7.0, 3.25) は 2 つの小数の組（Point）。負の数も書ける。
            end: (7.0, 3.25),
            // image() は、このテスト用の画像の参照を作る補助の関数。
            image: image(),
            // to_string() は、借りた文字（&str）から、持ち主のある String を作る。
            region: "r2".to_string(),
            seq: 6,
            // Shape::Radial は、列挙の 1 つの形（円）。
            shape: Shape::Radial,
            start: (0.5, -2.0),
        };

        // log_line_json は借りた値を受け取るので、&line と書く。
        let value = log_line_json(&line);

        // assert_eq!(左, 右) は、2 つが等しくなければテストを落とす。
        assert_eq!(
            value,
            // 期待する JSON を json! で書く。キーの順は、比べるときには関係ない。#ff00ab80 は [255, 0, 171, 128] を小文字 8 桁にしたもの。
            json!({
                "type": "op", "seq": 6, "op": "gradient", "region": "r2",
                "colors": ["#ff00ab80", "#0000ffff"], "shape": "radial",
                "start": [0.5, -2.0], "end": [7.0, 3.25],
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        );
    }

    #[test]
    fn stroke_の行は元の点と太さと小文字8桁の色とぼかしと結果の画像と通し番号を持つ() {
        let line = LogLine::Stroke {
            // 16 進にすると ff 00 ab 80。
            color: [255, 0, 171, 128],
            feather: 1.5,
            image: image(),
            points: vec![(0.5, -2.0), (7.0, 3.25)],
            region: None,
            seq: 6,
            widths: vec![4.0, 0.5],
        };

        let value = log_line_json(&line);

        assert_eq!(
            value,
            json!({
                "type": "op", "seq": 6, "op": "stroke",
                "points": [[0.5, -2.0], [7.0, 3.25]], "widths": [4.0, 0.5],
                "color": "#ff00ab80", "feather": 1.5,
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        );
    }

    #[test]
    fn smudge_の行は元の点と太さと_strength_と結果の画像と通し番号を持つ() {
        // ログの行の値を作る。image() は、画像の参照を作るこのファイルのテストの補助。
        let line = LogLine::Smudge {
            image: image(),
            // 点に負の値や小数が入っても、そのまま書かれる。
            points: vec![(0.5, -2.0), (7.0, 3.25)],
            region: None,
            seq: 6,
            strength: 0.75,
            width: 9.0,
        };

        // log_line_json は、行を JSON の値にする関数。&line は借りて渡す。
        let value = log_line_json(&line);

        // assert_eq!(左, 右) で、JSON の値どうしを比べる。右は json! で期待する形を書く（説明済み）。
        assert_eq!(
            value,
            json!({
                "type": "op", "seq": 6, "op": "smudge",
                // points は [x, y] の配列の配列。浮動小数の 3.25 や -2.0 は、そのままの数で書かれる。
                "points": [[0.5, -2.0], [7.0, 3.25]], "width": 9.0, "strength": 0.75,
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        );
    }

    #[test]
    fn stroke_と_smudge_の行は範囲を付けたときだけ_region_を書く() {
        let stroke = LogLine::Stroke {
            color: [255, 0, 171, 128],
            feather: 1.5,
            image: image(),
            points: vec![(0.5, -2.0), (7.0, 3.25)],
            region: Some("r1".to_string()),
            seq: 6,
            widths: vec![4.0, 0.5],
        };
        let smudge = LogLine::Smudge {
            image: image(),
            points: vec![(0.5, -2.0), (7.0, 3.25)],
            region: Some("r1".to_string()),
            seq: 6,
            strength: 0.75,
            width: 9.0,
        };

        assert_eq!(log_line_json(&stroke)["region"], "r1");
        assert_eq!(log_line_json(&smudge)["region"], "r1");
    }

    #[test]
    // place に負の値を入れて、そのまま書かれることも確かめる。
    fn patch_external_の行は外部の画像と_place_と結果の画像と通し番号を持つ() {
        let line = LogLine::PatchExternal {
            image: image(),
            place: Place {
                h: 20,
                w: 30,
                x: -4,
                y: 7,
            },
            region: "r2".to_string(),
            seq: 8,
            source: ImageRef {
                blob: "src".to_string(),
                height: 5,
                width: 4,
            },
        };

        let value = log_line_json(&line);

        assert_eq!(
            value,
            json!({
                "type": "op", "seq": 8, "op": "patch_external",
                "region": "r2",
                "source": {"blob": "src", "width": 4, "height": 5},
                "place": [-4, 7, 30, 20],
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        );
    }

    #[test]
    fn patch_self_の行は範囲と_offset_と結果の画像と通し番号を持つ() {
        // ログの行を作って、JSON に直す。
        let line = LogLine::PatchSelf {
            image: image(),
            offset: (-3, 12),
            region: "r2".to_string(),
            seq: 7,
        };

        let value = log_line_json(&line);

        assert_eq!(
            value,
            json!({
                "type": "op", "seq": 7, "op": "patch_self",
                "region": "r2", "offset": [-3, 12],
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        );
    }

    #[test]
    fn プロジェクトは範囲の一覧を持つ() {
        let project = Project {
            regions: vec![region()],
            ..sample_project()
        };

        let value = project_json(&project);

        assert_eq!(
            value["regions"],
            json!([{
                "id": "r1", "feather": 1.5,
                "polygon": [[1.0, 2.0], [30.5, 2.0], [30.5, 9.25]]
            }])
        );
    }

    #[test]
    fn 範囲を持つプロジェクトは書いて読むと元に戻る() {
        let project = Project {
            next_region: 3,
            regions: vec![
                region(),
                Region {
                    id: "r2".to_string(),
                    ..region()
                },
            ],
            ..sample_project()
        };

        let bytes = project_json(&project).to_string().into_bytes();

        assert_eq!(parse_project(&bytes).expect("読める"), project);
    }

    #[test]
    fn 小数の座標は何桁でも1ビットも変わらず戻る() {
        // 2 進数で割り切れない値（0.1 や 1/3 など）と、17 桁の値。serde_json の float_roundtrip を外すと、最後の桁がずれる値がある。
        let points = vec![
            (0.1, 1.0 / 3.0),
            (3_942.702_096_257_863_6, 906.936_731_525_110_3),
            (3_903.724_718_837_718_8, 1e-7),
        ];
        let project = Project {
            next_region: 2,
            regions: vec![Region {
                feather: 0.1 + 0.2,
                id: "r1".to_string(),
                polygon: points.clone(),
            }],
            ..sample_project()
        };

        let bytes = project_json(&project).to_string().into_bytes();
        let back = parse_project(&bytes).expect("読める");

        assert_eq!(back.regions[0].polygon, points);
        assert_eq!(back.regions[0].feather.to_bits(), (0.1_f64 + 0.2).to_bits());
    }

    #[test]
    fn regions_が無い_project_json_は範囲なしとして読める() {
        let mut value = project_json(&sample_project());
        value
            .as_object_mut()
            .expect("オブジェクト")
            .remove("regions");

        let project = parse_project(value.to_string().as_bytes()).expect("読める");

        assert!(project.regions.is_empty());
    }

    #[test]
    fn regions_の形が壊れていれば内部エラーになる() {
        let broken = [
            json!("x"),
            json!([{"feather": 1.0, "polygon": []}]),
            json!([{"id": "r1", "polygon": []}]),
            json!([{"id": "r1", "feather": 1.0}]),
            json!([{"id": "r1", "feather": 1.0, "polygon": [[1.0]]}]),
            json!([{"id": "r1", "feather": 1.0, "polygon": [[1.0, "a"]]}]),
            json!([{"id": "r1", "feather": 1.0, "polygon": [[1.0, 2.0, 3.0]]}]),
            // 範囲として使えない値。feather が負・NaN（JSON では null になる）、点が 3 つ未満。
            json!([{"id": "r1", "feather": -0.5, "polygon": [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]}]),
            json!([{"id": "r1", "feather": f64::NAN, "polygon": [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]}]),
            json!([{"id": "r1", "feather": 1.0, "polygon": [[0.0, 0.0], [4.0, 0.0]]}]),
            json!([{"id": "r1", "feather": 1.0, "polygon": []}]),
            // id が空文字。
            // id が空文字。
            json!([{"id": "", "feather": 1.0, "polygon": [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]}]),
            // feather が上限（MAX_FEATHER = 1000）を超える。
            // feather が上限（1000）を少し超える。
            json!([{"id": "r1", "feather": 1000.5, "polygon": [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]}]),
            // feather が桁違いに大きい（1e300 は 10 の 300 乗）。
            json!([{"id": "r1", "feather": 1e300, "polygon": [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]}]),
            // id の重複（2 つとも、1 つずつ見れば正しい範囲）。
            json!([
                {"id": "r1", "feather": 1.0, "polygon": [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]},
                {"id": "r1", "feather": 2.0, "polygon": [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]}
            ]),
        ];

        for regions in broken {
            let mut value = project_json(&sample_project());
            value["regions"] = regions.clone();

            let result = parse_project(value.to_string().as_bytes());

            assert!(matches!(result, Err(Error::Internal(_))), "{regions}");
        }
    }

    #[test]
    fn 範囲の_feather_は_0_と上限ちょうどと違う_id_の並びなら読める() {
        // feather は 0 以上 MAX_FEATHER（1000）以下ならよい（境目の 0 と 1000 は通る）。id が違えば、同じ形の範囲が並んでもよい。
        // 3 つの範囲（feather は 0・上限ちょうど・上限ちょうど、id は違う）。
        let regions = json!([
            {"id": "r1", "feather": 0.0, "polygon": [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]},
            {"id": "r2", "feather": 1000.0, "polygon": [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]},
            {"id": "r3", "feather": 1000.0, "polygon": [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]}
        ]);
        // 正しい project.json の JSON を作り、regions だけ差し替える。
        let mut value = project_json(&sample_project());
        // regions を書き換える。次の範囲の番号は、使われた番号（r3）より大きくしておく。
        value["regions"] = regions;
        value["next_region"] = json!(4);

        // 読める。
        let project = parse_project(value.to_string().as_bytes()).expect("読める");

        // id の並び（&str にして比べる）。
        let ids: Vec<&str> = project.regions.iter().map(|r| r.id.as_str()).collect();
        // 3 つとも、順番どおり。
        assert_eq!(ids, ["r1", "r2", "r3"]);
    }

    // 名前と戻し元を持つチェックポイントの見本（範囲 r1 を残している）。
    fn checkpoint() -> Checkpoint {
        Checkpoint {
            id: "cp-0001".to_string(),
            image: image(),
            name: Some("下書き".to_string()),
            project_revision: 5,
            regions: vec![region()],
            restored_from: Some("cp-0000".to_string()),
            seq: 4,
        }
    }

    // チェックポイントを 1 つ持つ project の JSON（次の範囲の番号は 2）。壊れた形を作るもとにする。
    fn checkpointed_json() -> serde_json::Value {
        let project = Project {
            checkpoints: vec![checkpoint()],
            next_region: 2,
            regions: vec![region()],
            ..sample_project()
        };
        project_json(&project)
    }

    #[test]
    fn checkpoint_の行は_id_と名前とそのときの画像と通し番号を持つ() {
        let named = LogLine::Checkpoint {
            id: "cp-0003".to_string(),
            image: image(),
            name: Some("下書き".to_string()),
            seq: 9,
        };
        let unnamed = LogLine::Checkpoint {
            id: "cp-0004".to_string(),
            image: image(),
            name: None,
            seq: 10,
        };

        assert_eq!(
            log_line_json(&named),
            json!({
                "type": "op", "seq": 9, "op": "checkpoint", "id": "cp-0003", "name": "下書き",
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        );
        assert_eq!(log_line_json(&unnamed)["name"], json!(null));
    }

    #[test]
    fn rollback_の行は新しい_id_と戻し元と戻した画像と通し番号を持つ() {
        let line = LogLine::Rollback {
            id: "cp-0005".to_string(),
            image: image(),
            restored_from: "cp-0002".to_string(),
            seq: 11,
        };

        assert_eq!(
            log_line_json(&line),
            json!({
                "type": "op", "seq": 11, "op": "rollback", "id": "cp-0005",
                "restored_from": "cp-0002",
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        );
    }

    #[test]
    fn プロジェクトはチェックポイントの一覧と次の範囲の番号を持つ() {
        let value = checkpointed_json();

        assert_eq!(value["next_region"], 2);
        assert_eq!(
            value["checkpoints"],
            json!([{
                "id": "cp-0001", "name": "下書き", "project_revision": 5, "seq": 4,
                "restored_from": "cp-0000",
                "image": {"blob": "abc", "width": 2, "height": 3},
                "regions": [{
                    "id": "r1", "feather": 1.5,
                    "polygon": [[1.0, 2.0], [30.5, 2.0], [30.5, 9.25]]
                }]
            }])
        );
    }

    #[test]
    fn チェックポイントを持つプロジェクトは書いて読むと元に戻る() {
        let unnamed = Checkpoint {
            id: "cp-0002".to_string(),
            name: None,
            regions: Vec::new(),
            restored_from: None,
            ..checkpoint()
        };
        let project = Project {
            checkpoints: vec![checkpoint(), unnamed],
            // r1 が使われているので、次の番号は 2 以上。戻して消えた範囲があるつもりで 7 にする。
            next_region: 7,
            regions: vec![region()],
            ..sample_project()
        };

        let bytes = project_json(&project).to_string().into_bytes();

        assert_eq!(parse_project(&bytes).expect("読める"), project);
    }

    #[test]
    fn チェックポイントも次の範囲の番号も無い古い_project_json_は読めて番号は最大に1を足した値になる()
     {
        let old = Project {
            next_region: 5,
            regions: vec![
                Region {
                    id: "r4".to_string(),
                    ..region()
                },
                region(),
            ],
            ..sample_project()
        };
        let mut value = project_json(&old);
        let object = value.as_object_mut().expect("オブジェクト");
        object.remove("checkpoints");
        object.remove("next_region");

        let project = parse_project(value.to_string().as_bytes()).expect("読める");

        assert!(project.checkpoints.is_empty());
        assert_eq!(project.next_region, 5);
        assert_eq!(project.regions, old.regions);
    }

    #[test]
    fn 範囲も無い古い_project_json_の次の範囲の番号は1() {
        let mut value = project_json(&sample_project());
        let object = value.as_object_mut().expect("オブジェクト");
        object.remove("checkpoints");
        object.remove("next_region");
        object.remove("regions");

        let project = parse_project(value.to_string().as_bytes()).expect("読める");

        assert_eq!(project.next_region, 1);
    }

    #[test]
    fn 次の範囲の番号が使われた番号以下なら内部エラーになる() {
        // project.json の範囲（r1）と、チェックポイントの範囲（r1）のどちらが使った番号でも、同じ。r1 を使っているので、1 以下は断る。
        for next in [json!(0), json!(1), json!("2"), json!(-1)] {
            let mut value = checkpointed_json();
            value["next_region"] = next.clone();

            let result = parse_project(value.to_string().as_bytes());

            assert!(matches!(result, Err(Error::Internal(_))), "{next}");
        }
        // 戻して project.json の範囲が空になっても、チェックポイントが持つ範囲（r1）の番号は、使われたものとして数える。
        let mut value = checkpointed_json();
        value["regions"] = json!([]);
        value["next_region"] = json!(1);

        let result = parse_project(value.to_string().as_bytes());

        assert!(matches!(result, Err(Error::Internal(_))));
    }

    #[test]
    fn 次の範囲の番号の項目が無ければチェックポイントの範囲も数えて決める() {
        let mut value = checkpointed_json();
        value["regions"] = json!([]);
        value["checkpoints"][0]["regions"][0]["id"] = json!("r6");
        value
            .as_object_mut()
            .expect("オブジェクト")
            .remove("next_region");

        let project = parse_project(value.to_string().as_bytes()).expect("読める");

        assert_eq!(project.next_region, 7);
    }

    #[test]
    fn checkpoints_の形が壊れていれば内部エラーになる() {
        let good = checkpointed_json()["checkpoints"][0].clone();
        let with = |key: &str, value: serde_json::Value| {
            let mut item = good.clone();
            item[key] = value;
            json!([item])
        };
        let without = |key: &str| {
            let mut item = good.clone();
            item.as_object_mut().expect("オブジェクト").remove(key);
            json!([item])
        };
        let broken = [
            json!("x"),
            json!({}),
            // id の形が違う（cp- と数字だけ）。
            with("id", json!("")),
            with("id", json!("cp-")),
            with("id", json!("cp-x")),
            with("id", json!("cp-+1")),
            with("id", json!("cp-1/../..")),
            with("id", json!("r1")),
            with("id", json!(1)),
            without("id"),
            // 型が違う、または無い。
            with("name", json!(5)),
            with("restored_from", json!(5)),
            with("seq", json!("4")),
            without("seq"),
            without("project_revision"),
            without("image"),
            with("image", json!({"blob": "abc"})),
            // 範囲は必ず配列で持つ。中身が壊れている場合も断る。
            without("regions"),
            with("regions", json!("x")),
            with("regions", json!([{"id": "r1"}])),
            // 同じ id が 2 つ。
            json!([good.clone(), good.clone()]),
        ];

        for checkpoints in broken {
            let mut value = checkpointed_json();
            value["checkpoints"] = checkpoints.clone();

            let result = parse_project(value.to_string().as_bytes());

            assert!(matches!(result, Err(Error::Internal(_))), "{checkpoints}");
        }
    }

    #[test]
    fn 番号が同じなら_id_の書き方が違っても重なりとして内部エラーになる() {
        let good = checkpointed_json()["checkpoints"][0].clone();
        let renamed = |id: &str| {
            let mut item = good.clone();
            item["id"] = json!(id);
            item
        };
        let overlapping = [
            // cp-0001 と cp-1 は、同じ番号 1。
            json!([renamed("cp-0001"), renamed("cp-1")]),
            json!([renamed("cp-1"), renamed("cp-00001")]),
        ];

        for checkpoints in overlapping {
            let mut value = checkpointed_json();
            value["checkpoints"] = checkpoints.clone();

            let result = parse_project(value.to_string().as_bytes());

            assert!(matches!(result, Err(Error::Internal(_))), "{checkpoints}");
        }
    }

    #[test]
    fn 番号が違えば_id_の桁数が違っても読める() {
        let good = checkpointed_json()["checkpoints"][0].clone();
        let renamed = |id: &str| {
            let mut item = good.clone();
            item["id"] = json!(id);
            item
        };
        let mut value = checkpointed_json();
        value["checkpoints"] = json!([renamed("cp-1"), renamed("cp-0002"), renamed("cp-10")]);

        let project = parse_project(value.to_string().as_bytes()).expect("読める");

        assert_eq!(project.checkpoints.len(), 3);
    }
}
