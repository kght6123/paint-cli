// log.ndjson を読んで、再生する形にする。行の読み方の部品は ops_json.rs と同じ。
use crate::ops_json::{Fields, known, line_error, member, object, object_line, parse_op, text};
use paint_usecase::apply::ApplyError;
use paint_usecase::op::Op;
use paint_usecase::replay::{LoggedInit, LoggedOp, ReplayLog};
use paint_usecase::store::{FORMAT_VERSION, ImageRef};
use serde_json::Value;

/// 再生するログを読む。1 行目はヘッダ、2 行目は init、そのあとは通し番号の続く操作の行。改行で終わらない最後の行は、書きかけ（未確定）として飛ばす。
/// # Errors
/// ヘッダや init の行が無い、行が読めない、知らない op や項目がある、通し番号が続かないとき（2。`line` はその行）。
pub fn parse_log(bytes: &[u8]) -> Result<ReplayLog, ApplyError> {
    // split_inclusive は、区切り（改行）を行の末尾に残して分ける。
    let mut lines: Vec<&[u8]> = bytes.split_inclusive(|byte| *byte == b'\n').collect();
    // pop_if は、最後の要素が条件に合うときだけ取り出す。b"\n" はバイトの並び。
    let partial = lines.pop_if(|line| !line.ends_with(b"\n"));
    let skipped_line = partial.map(|_| lines.len() + 1);
    let input_blake3 = header_line(lines.first()).map_err(|reason| line_error(1, reason))?;
    let init = init_line(lines.get(1)).map_err(|reason| line_error(2, reason))?;
    let ops = lines
        .iter()
        .enumerate()
        // skip(2) は先頭の 2 つ（ヘッダと init）を飛ばす。enumerate の番号は飛ばしたあとも元のまま。
        .skip(2)
        .map(|(index, line)| op_line(index, line).map_err(|reason| line_error(index + 1, reason)))
        .collect::<Result<_, _>>()?;

    Ok(ReplayLog {
        init,
        input_blake3,
        ops,
        skipped_line,
    })
}

// &&[u8] は、行の借用の借用（Vec の要素を借りたもの）。
fn header_line(line: Option<&&[u8]>) -> Result<String, String> {
    let line = line.ok_or_else(|| "ログにヘッダの行がありません".to_string())?;
    let all = object_line(line)?;
    let fields = known(&all, &["type", "format", "app_version", "input_blake3"])?;
    // is_none_or は「無いか、条件を満たす」。
    if fields.get("type").is_none_or(|kind| kind != "header") {
        return Err("1 行目はヘッダ（type が header）にしてください".to_string());
    }
    let format: u32 = member(fields, "format")?;
    if format != FORMAT_VERSION {
        return Err(format!(
            "ログの形式 {format} には対応していません（対応は {FORMAT_VERSION}）"
        ));
    }
    // 値は使わず、文字であることだけ確かめる。? は失敗のときだけその場で抜け、成功の値は捨てる（let _ = は使わない）。
    text(fields, "app_version")?;

    text(fields, "input_blake3")
}

// 2 行目は、通し番号 1 の init の行。
fn init_line(line: Option<&&[u8]>) -> Result<LoggedInit, String> {
    let line = line.ok_or_else(|| "ログに init の行がありません".to_string())?;
    let all = numbered_fields(line, 1)?;
    let fields = known(&all, &["type", "seq", "op", "image"])?;
    if text(fields, "op")? != "init" {
        return Err("2 行目は init の行にしてください".to_string());
    }

    Ok(LoggedInit {
        image: image(fields)?,
        line: 2,
    })
}

// 操作の行は、seq と image を除くと ops.ndjson の 1 行と同じ形なので、同じ parse_op で読む。
fn op_line(index: usize, line: &[u8]) -> Result<LoggedOp, String> {
    let seq = u64::try_from(index).map_err(|error| error.to_string())?;
    let all = numbered_fields(line, seq)?;
    // JSON の表は書き換えず、要る項目だけを複製して新しい表を作る。
    let rest: Fields = all
        .iter()
        .filter(|(name, _)| *name != "seq" && *name != "image")
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    // parse_op の代わりに logged_op を呼ぶ。? は、Err ならその場で返す。
    let op = logged_op(&rest)?;
    // id を省くと番号が振り直されるので、ログの行では必須。{ id: None, .. } は「id が無い」形。| は「または」。
    if matches!(
        op,
        Op::Checkpoint { id: None, .. }
            | Op::RegionAdd { id: None, .. }
            | Op::Rollback { id: None, .. }
    ) {
        return Err("ログの行には id が要ります".to_string());
    }
    let logged = logged_image(&all, &op)?;

    Ok(LoggedOp {
        image: logged,
        line: index + 1,
        op,
        seq,
    })
}

// ログの op の行を読む。ops.ndjson と同じ読み方（parse_op）の前に、ログだけの決まり（smooth を書けない）を確かめる。
// Fields は、JSON のオブジェクトの型の別名。&Fields は借りる。Err の中身は、人が読む文（String）。
fn logged_op(fields: &Fields) -> Result<Op, String> {
    // 値は使わず、断るかどうかだけを確かめる（Err ならここで抜ける）。
    reject_smooth(fields)?;

    // 最後の式（; が無い）が、戻り値。
    parse_op(fields)
}

// ログの region_add は、なめらかにした後の点を polygon に持つので、smooth は書けない（知らない項目として断る。false でも同じ）。
// Result<(), String> は、成功なら値なし（()）、失敗なら説明の文。
fn reject_smooth(fields: &Fields) -> Result<(), String> {
    // region が文字（fill など）なら as_object は None。オブジェクトのときだけ smooth の有無を見る。
    // get は Option<&Value>。and_then(Value::as_object) は、オブジェクトのときだけ Some にする（関数の名前をそのまま渡す）。is_some_and は、Some のときだけ条件を調べる。|region| ... はクロージャ。contains_key は、その名前の項目があるか。
    let found = fields
        .get("region")
        .and_then(Value::as_object)
        .is_some_and(|region| region.contains_key("smooth"));
    // found が true（smooth の項目がある）ときだけ入る。
    if found {
        // return は、関数をここで抜ける。to_string は、&str から String を作る。
        return Err("知らない項目です: smooth".to_string());
    }

    // () は「値なし」。成功の印。
    Ok(())
}

// 通し番号は行の順に 1 ずつ増える。抜けや入れ替わりは、壊れたログとして断る。
fn numbered_fields(line: &[u8], seq: u64) -> Result<Fields, String> {
    let fields = object_line(line)?;
    if fields.get("type").is_none_or(|kind| kind != "op") {
        return Err("操作の行は type を op にしてください".to_string());
    }
    if fields.get("seq").and_then(Value::as_u64) != Some(seq) {
        return Err(format!(
            "通し番号が続いていません（この行は {seq} のはずです）"
        ));
    }

    Ok(fields)
}

// region_add は画像を変えないので、行に image が無い。
fn logged_image(fields: &Fields, op: &Op) -> Result<Option<ImageRef>, String> {
    if matches!(op, Op::RegionAdd { .. }) {
        return known(fields, &["type", "seq", "op", "region"]).map(|_| None);
    }

    image(fields).map(Some)
}

// image は、blob の名前と大きさ。
fn image(fields: &Fields) -> Result<ImageRef, String> {
    let image = known(object(fields, "image")?, &["blob", "width", "height"])?;

    Ok(ImageRef {
        blob: text(image, "blob")?,
        height: member(image, "height")?,
        width: member(image, "width")?,
    })
}

#[cfg(test)]
mod tests {
    use super::parse_log;
    use paint_usecase::error::Error;
    use paint_usecase::op::Op;

    const HEADER: &str = r#"{"type":"header","format":1,"app_version":"0.1.0","input_blake3":"a"}"#;
    const INIT: &str =
        r#"{"type":"op","seq":1,"op":"init","image":{"blob":"a","width":4,"height":3}}"#;
    const MARK: &str = r#"{"type":"op","seq":2,"op":"checkpoint","id":"cp-0001","name":null,"image":{"blob":"a","width":4,"height":3}}"#;
    const ADD: &str = r#"{"type":"op","seq":3,"op":"region_add","region":{"id":"r1","polygon":[[0,0],[1,0],[1,1]],"feather":0}}"#;

    #[test]
    fn ヘッダと_init_と操作の行を読んで行番号と通し番号を持つ() {
        let text = format!("{HEADER}\n{INIT}\n{MARK}\n{ADD}\n");

        let log = parse_log(text.as_bytes()).expect("読める");

        assert_eq!(log.input_blake3, "a");
        assert_eq!((log.init.line, log.init.image.width), (2, 4));
        assert_eq!((log.ops[0].line, log.ops[0].seq), (3, 2));
        assert!(log.ops[0].image.is_some());
        assert!(matches!(log.ops[1].op, Op::RegionAdd { .. }));
        assert_eq!(log.ops[1].image, None);
        assert_eq!(log.skipped_line, None);
    }

    #[test]
    fn 改行で終わらない最後の行は飛ばしてその行番号を持つ() {
        let text = format!("{HEADER}\n{INIT}\n{MARK}\n{{\"type\":\"op\",\"se");

        let log = parse_log(text.as_bytes()).expect("読める");

        assert_eq!(log.ops.len(), 1);
        assert_eq!(log.skipped_line, Some(4));
    }

    #[test]
    fn ログの範囲とチェックポイントと巻き戻しの行は_id_が無ければ引数エラーになる() {
        let rollback = r#"{"type":"op","seq":2,"op":"rollback","id":"rb-0001","restored_from":"cp-0001","image":{"blob":"a","width":4,"height":3}}"#;
        let cases = [
            (MARK.to_string(), r#""id":"cp-0001","#),
            (ADD.replace("\"seq\":3", "\"seq\":2"), r#""id":"r1","#),
            (rollback.to_string(), r#""id":"rb-0001","#),
        ];

        for (line, id) in cases {
            let with_id = format!("{HEADER}\n{INIT}\n{line}\n");
            let without_id = with_id.replace(id, "");

            let read = parse_log(with_id.as_bytes());
            let failed = parse_log(without_id.as_bytes()).expect_err(&without_id);

            assert!(read.is_ok(), "{with_id}");
            assert_eq!(failed.line, Some(3), "{without_id}");
            assert!(
                matches!(failed.error, Error::InvalidInput(_)),
                "{without_id}"
            );
        }
    }

    #[test]
    // 名前が長いので、rustfmt が { を次の行に置く。中身は普通の関数と同じ。
    fn ログの_region_add_は_smooth_を書けず_false_でも知らない項目として_3_行目の引数エラーになる()
    {
        // 文字の配列を 1 つずつ取り出す。true と false の両方で、同じ確かめをする。
        for smooth in ["true", "false"] {
            // ADD は、テストの region_add の行（定数）。replace は、文字を置き換えた新しい文字を返す。ここでは feather の後ろに smooth を足す。
            let line = ADD.replace(
                "\"feather\":0",
                // format! で作った文字を借りて、replace の 2 つ目の引数にする。{smooth} は変数の値。
                &format!("\"feather\":0,\"smooth\":{smooth}"),
            );
            // {HEADER} と {INIT} は、同じ名前の定数。{} は、後ろの引数を埋める。ADD の seq は 3（MARK を挟む並び用）なので、MARK を省くここでは 2 に直す。
            let text = format!(
                "{HEADER}\n{INIT}\n{}\n",
                line.replace("\"seq\":3", "\"seq\":2")
            );

            // as_bytes は、文字を byte の並びとして借りる。expect_err は、Err の中身を取り出す（Ok なら &text を添えて panic。expect の反対）。
            let failed = parse_log(text.as_bytes()).expect_err(&text);

            // line は Option（行番号）。Some(3) は 3 行目。{text} は変数の値を埋める。
            assert_eq!(failed.line, Some(3), "{text}");
            // matches! は、形が合うかを bool にする。_ は中身を使わない印。
            assert!(matches!(failed.error, Error::InvalidInput(_)), "{text}");
        }
    }

    #[test]
    fn ヘッダの_app_version_は文字でなければ_1_行目の引数エラーになる() {
        // replace を 4 回使い、app_version を「欠けている・数値・null・配列」に変えた 4 つのヘッダを作る。
        let broken = [
            HEADER.replace(r#""app_version":"0.1.0","#, ""),
            HEADER.replace(r#""0.1.0""#, "1"),
            HEADER.replace(r#""0.1.0""#, "null"),
            HEADER.replace(r#""0.1.0""#, r#"["0.1.0"]"#),
        ];

        for header in broken {
            let text = format!("{header}\n{INIT}\n");

            let failed = parse_log(text.as_bytes()).expect_err(&text);

            assert_eq!(failed.line, Some(1), "{text}");
            assert!(matches!(failed.error, Error::InvalidInput(_)), "{text}");
        }
    }

    #[test]
    fn ヘッダの_app_version_が文字なら空でも読める() {
        // 文字（空でもよい）の app_version を順に試す。
        for version in ["0.1.0", ""] {
            let header = HEADER.replace("0.1.0", version);
            let text = format!("{header}\n{INIT}\n");

            let read = parse_log(text.as_bytes());

            assert!(read.is_ok(), "{text}");
        }
    }

    #[test]
    fn 壊れたログは行番号つきの引数エラーになる() {
        let no_image = r#"{"type":"op","seq":2,"op":"checkpoint","id":"cp-0001","name":null}"#;
        // replace は、合う部分を置きかえた新しい文字を作る。
        let extra = ADD.replace("\"seq\":3", "\"seq\":2,\"image\":{}");
        let cases: [(String, usize); 10] = [
            (String::new(), 1),
            (format!("{INIT}\n"), 1),
            (format!("{}\n", HEADER.replace(":1,", ":2,")), 1),
            (format!("{HEADER}\n"), 2),
            (
                format!("{HEADER}\n{}\n", MARK.replace("\"seq\":2", "\"seq\":1")),
                2,
            ),
            (format!("{HEADER}\n{INIT}\n{ADD}\n"), 3),
            (format!("{HEADER}\n{INIT}\n{no_image}\n"), 3),
            (format!("{HEADER}\n{INIT}\n{extra}\n"), 3),
            (format!("{HEADER}\n{INIT}\n\n"), 3),
            (
                format!("{HEADER}\n{INIT}\n{}\n", MARK.replace("checkpoint", "init")),
                3,
            ),
        ];

        for (text, line) in cases {
            let failed = parse_log(text.as_bytes()).expect_err(&text);

            assert_eq!(failed.line, Some(line), "{text}");
            assert!(matches!(failed.error, Error::InvalidInput(_)), "{text}");
        }
    }
}
