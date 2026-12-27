use paint_usecase::apply::{ApplyError, NumberedOp};
use paint_usecase::error::Error;
use paint_usecase::op::Op;
use paint_usecase::store::ImageRef;
use paint_usecase::{Place, Point, parse_color};
use serde_json::{Map, Value};

type Fields = Map<String, Value>;

pub fn parse_ops(bytes: &[u8]) -> Result<Vec<NumberedOp>, ApplyError> {
    bytes
        .split(|byte| *byte == b'\n')
        .enumerate()
        .filter(|(_, line)| !line.trim_ascii().is_empty())
        .map(|(index, line)| numbered(index + 1, line))
        .collect()
}

fn numbered(number: usize, line: &[u8]) -> Result<NumberedOp, ApplyError> {
    object_line(line)
        .and_then(|fields| parse_op(&fields))
        .map(|op| NumberedOp { line: number, op })
        .map_err(|reason| line_error(number, reason))
}

pub(crate) fn line_error(number: usize, reason: String) -> ApplyError {
    ApplyError {
        error: Error::InvalidInput(reason),
        line: Some(number),
    }
}

pub(crate) fn object_line(line: &[u8]) -> Result<Fields, String> {
    serde_json::from_slice(line)
        .map_err(|error| format!("JSON のオブジェクトではありません: {error}"))
}

pub(crate) fn parse_op(fields: &Fields) -> Result<Op, String> {
    if fields.get("type").is_some_and(|kind| kind != "op") {
        return Err("type は \"op\" だけです".to_string());
    }
    let name = text(fields, "op")?;
    match name.as_str() {
        "checkpoint" => checkpoint_op(fields),
        "fill" => fill_op(fields),
        "patch_external" => patch_external_op(fields),
        "patch_self" => patch_self_op(fields),
        "region_add" => region_add_op(fields),
        "rollback" => rollback_op(fields),
        other => Err(format!("知らない op です: {other}")),
    }
}

fn checkpoint_op(fields: &Fields) -> Result<Op, String> {
    let fields = known(fields, &["type", "op", "id", "name"])?;
    Ok(Op::Checkpoint {
        id: optional_text(fields, "id")?,
        name: optional_text(fields, "name")?,
    })
}

fn fill_op(fields: &Fields) -> Result<Op, String> {
    let fields = known(fields, &["type", "op", "region", "color"])?;
    let color = text(fields, "color")?;

    Ok(Op::Fill {
        color: parse_color(&color)
            .map_err(|_| format!("color は #rrggbb か #rrggbbaa の形にしてください: {color}"))?,
        region: text(fields, "region")?,
    })
}

fn patch_external_op(fields: &Fields) -> Result<Op, String> {
    let fields = known(fields, &["type", "op", "region", "source", "place"])?;
    let source = known(object(fields, "source")?, &["blob", "width", "height"])?;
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
    let region = known(object(fields, "region")?, &["id", "polygon", "feather"])?;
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
    })
}

fn rollback_op(fields: &Fields) -> Result<Op, String> {
    let fields = known(fields, &["type", "op", "id", "restored_from"])?;
    Ok(Op::Rollback {
        id: optional_text(fields, "id")?,
        restored_from: text(fields, "restored_from")?,
    })
}

pub(crate) fn known<'a>(fields: &'a Fields, names: &[&str]) -> Result<&'a Fields, String> {
    match fields.keys().find(|key| !names.contains(&key.as_str())) {
        Some(key) => Err(format!("知らない項目です: {key}")),
        None => Ok(fields),
    }
}

pub(crate) fn text(fields: &Fields, name: &str) -> Result<String, String> {
    optional_text(fields, name)?.ok_or_else(|| format!("{name} がありません"))
}

fn optional_text(fields: &Fields, name: &str) -> Result<Option<String>, String> {
    match fields.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(found)) => Ok(Some(found.clone())),
        Some(_) => Err(format!("{name} は文字にしてください")),
    }
}

pub(crate) fn object<'a>(fields: &'a Fields, name: &str) -> Result<&'a Fields, String> {
    fields
        .get(name)
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{name} はオブジェクトにしてください"))
}

fn array<'a, const N: usize>(fields: &'a Fields, name: &str) -> Result<&'a [Value; N], String> {
    fields
        .get(name)
        .and_then(Value::as_array)
        .and_then(|items| items.as_slice().try_into().ok())
        .ok_or_else(|| format!("{name} は {N} 個の数の配列にしてください"))
}

pub(crate) fn integer<T: TryFrom<i64>>(value: &Value, name: &str) -> Result<T, String> {
    value
        .as_i64()
        .and_then(|number| T::try_from(number).ok())
        .ok_or_else(|| format!("{name} は範囲内の整数にしてください"))
}

pub(crate) fn member<T: TryFrom<i64>>(fields: &Fields, name: &str) -> Result<T, String> {
    integer(fields.get(name).unwrap_or(&Value::Null), name)
}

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
    use paint_usecase::op::Op;
    use paint_usecase::store::{ImageRef, LogLine, Region};
    use paint_usecase::{Place, Rgba};

    const RED: Rgba = [255, 0, 16, 128];

    fn image(blob: &str) -> ImageRef {
        ImageRef {
            blob: blob.to_string(),
            height: 3,
            width: 4,
        }
    }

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
        for (line, op) in state_pairs().into_iter().chain(paint_pairs()) {
            let mut value = log_line_json(&line);
            let fields = value.as_object_mut().expect("オブジェクト");
            fields.remove("seq");
            fields.remove("image");

            let parsed = parse_ops(value.to_string().as_bytes()).expect("読める");

            assert_eq!(parsed, [NumberedOp { line: 1, op }]);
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
        ];

        for line in bad {
            let text = format!("{{\"op\":\"checkpoint\"}}\n{line}\n");

            let failed = parse_ops(text.as_bytes()).expect_err(line);

            assert_eq!(failed.line, Some(2), "{line}");
            assert!(matches!(failed.error, Error::InvalidInput(_)), "{line}");
        }
    }
}
