// 読み取り API（GET /api/…）。paint-usecase の読み取りのユースケースだけを呼ぶ。書き込みや project_revision を変える呼び出しは使わない。
// リクエストのたびに、保存を開き直す（共有ロックは、その 1 回のあいだだけ。書く paint の邪魔をしない）。
use crate::http::{Request, Response};
use paint_usecase::browse::snapshot_png;
use paint_usecase::codec::ImageCodec;
use paint_usecase::diff::{DiffInfo, DiffRequest, DiffSide, compare_checkpoints};
use paint_usecase::error::Error;
use paint_usecase::store::{Project, ProjectReader};
use serde_json::{Value, json};

// id（cp-0001 や current）に使える長さの上限。
const MAX_ID_LEN: usize = 64;

/// /api/ の下の道に答える。エラーは JSON（存在しない cp は 404、引数の誤りは 400）。
#[must_use]
pub fn handle<R: ProjectReader>(
    request: &Request,
    open: &impl Fn() -> Result<R, Error>,
    codec: &impl ImageCodec,
) -> Response {
    let answered = match request.path.as_str() {
        "/api/project" => project(open),
        "/api/image" => image(request, open, codec),
        "/api/diff" => diff(request, open, codec),
        "/api/diff-image" => diff_image(request, open, codec),
        _ => Err(Error::NotFound("その道はありません".to_string())),
    };

    answered.unwrap_or_else(|error| error_response(&error))
}

// GET /api/project: project.json の要約（幅・高さ・版・チェックポイント・範囲）。
fn project<R: ProjectReader>(open: &impl Fn() -> Result<R, Error>) -> Result<Response, Error> {
    let project = open()?.read_project()?;

    Ok(Response::json(&project_json(&project)))
}

// GET /api/image?cp=<id|current>: その時点の絵を PNG で。
fn image<R: ProjectReader>(
    request: &Request,
    open: &impl Fn() -> Result<R, Error>,
    codec: &impl ImageCodec,
) -> Result<Response, Error> {
    let which = param(&request.query, "cp")?;
    let exported = snapshot_png(&open()?, codec, which)?;

    Ok(Response::png(exported.png))
}

// GET /api/diff?from=<cp>&to=<cp>: 既存の diff の JSON。比較画像のパスは含めない（画像は /api/diff-image）。何も書かない。
fn diff<R: ProjectReader>(
    request: &Request,
    open: &impl Fn() -> Result<R, Error>,
    codec: &impl ImageCodec,
) -> Result<Response, Error> {
    let compared = compare_checkpoints(&open()?, codec, &diff_request(request)?)?;

    Ok(Response::json(&diff_json(&compared.info)))
}

// GET /api/diff-image?from=<cp>&to=<cp>&kind=before|after|absdiff|bbox: 比較画像 1 枚を PNG で。
fn diff_image<R: ProjectReader>(
    request: &Request,
    open: &impl Fn() -> Result<R, Error>,
    codec: &impl ImageCodec,
) -> Result<Response, Error> {
    let kind = param(&request.query, "kind")?;
    let compared = compare_checkpoints(&open()?, codec, &diff_request(request)?)?;
    let png = match kind {
        "before" => compared.pngs.before,
        "after" => compared.pngs.after,
        "absdiff" => compared.pngs.absdiff,
        "bbox" => compared.pngs.bbox,
        _ => {
            return Err(Error::InvalidInput(
                "kind は before・after・absdiff・bbox のどれかにしてください".to_string(),
            ));
        }
    };

    Ok(Response::png(png))
}

fn diff_request(request: &Request) -> Result<DiffRequest, Error> {
    Ok(DiffRequest {
        from: param(&request.query, "from")?.to_string(),
        to: param(&request.query, "to")?.to_string(),
    })
}

// 問い合わせの 1 つの値。ちょうど 1 回あり、英数字・_・- だけの短い文字のときだけ通す（%エンコードや .. は、そもそも通さない）。
fn param<'a>(query: &'a str, name: &str) -> Result<&'a str, Error> {
    let mut values = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(key, _)| *key == name)
        .map(|(_, value)| value);
    let (Some(value), None) = (values.next(), values.next()) else {
        return Err(Error::InvalidInput(format!(
            "{name} を 1 つだけ付けてください"
        )));
    };
    let valid = !value.is_empty()
        && value.len() <= MAX_ID_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if !valid {
        return Err(Error::InvalidInput(format!(
            "{name} は英数字・_・- だけの {MAX_ID_LEN} 文字までにしてください"
        )));
    }

    Ok(value)
}

// usecase のエラーを、状態と JSON にする。内部の事情（パスなど）は、404 と 400 以外では返さない。
fn error_response(error: &Error) -> Response {
    match error {
        Error::NotFound(message) => Response::error(404, "not_found", message),
        Error::InvalidInput(message) => Response::error(400, "invalid_input", message),
        Error::Conflict(_) => Response::error(
            409,
            "conflict",
            "書き込み中のため読めません。少し待ってからもう一度",
        ),
        Error::HashMismatch(_) => {
            Response::error(500, "hash_mismatch", "保存された画像の中身が合いません")
        }
        Error::Internal(_) => Response::error(500, "internal", "内部エラーです"),
    }
}

fn project_json(project: &Project) -> Value {
    json!({
        "width": project.image.width,
        "height": project.image.height,
        "project_revision": project.project_revision,
        "checkpoints": project.checkpoints.iter().map(|checkpoint| json!({
            "id": checkpoint.id,
            "name": checkpoint.name,
            "project_revision": checkpoint.project_revision,
            "seq": checkpoint.seq,
            "restored_from": checkpoint.restored_from,
            "width": checkpoint.image.width,
            "height": checkpoint.image.height,
        })).collect::<Vec<_>>(),
        "regions": project.regions.iter().map(|region| json!({
            "id": region.id,
            "feather": region.feather,
            "polygon": region.polygon.iter().map(|&(x, y)| json!([x, y])).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

// paint diff の JSON と同じ項目（比較画像のパスの images と、command は除く）。
fn diff_json(info: &DiffInfo) -> Value {
    let max = info.max_channel_diff;

    json!({
        "from": side_json(&info.from),
        "to": side_json(&info.to),
        "project_revision": info.project_revision,
        "size_changed": info.from.width != info.to.width || info.from.height != info.to.height,
        "canvas": { "width": info.canvas_width, "height": info.canvas_height },
        "changed_pixels": info.changed_pixels,
        "bbox": info.bbox.map(|bbox| json!({ "x": bbox.x, "y": bbox.y, "w": bbox.width, "h": bbox.height })),
        "tiles": info.tiles,
        "max_channel_diff": { "r": max[0], "g": max[1], "b": max[2], "a": max[3] },
        "regions": {
            "added": info.regions.added,
            "changed": info.regions.changed,
            "removed": info.regions.removed,
        },
    })
}

fn side_json(side: &DiffSide) -> Value {
    json!({
        "checkpoint_id": side.id,
        "project_revision": side.project_revision,
        "width": side.width,
        "height": side.height,
        "blob": side.blob,
    })
}

#[cfg(test)]
mod tests {
    use super::handle;
    use crate::testing::{FakeCodec, MemorySource, get};
    use paint_usecase::error::Error;
    use serde_json::Value;
    use std::cell::Cell;

    fn open() -> Result<MemorySource, Error> {
        Ok(MemorySource::sample())
    }

    fn body(response: &crate::http::Response) -> Value {
        serde_json::from_slice(&response.body).expect("本文は JSON")
    }

    #[test]
    fn project_は幅と高さと版とチェックポイントと範囲を返す() {
        let response = handle(&get("/api/project", ""), &open, &FakeCodec);
        let value = body(&response);

        assert_eq!(response.status, 200);
        assert_eq!(value["width"], 2);
        assert_eq!(value["height"], 1);
        assert_eq!(value["project_revision"], 4);
        assert_eq!(value["checkpoints"][0]["id"], "cp-0001");
        assert_eq!(value["checkpoints"][0]["name"], "赤");
        assert_eq!(value["checkpoints"][0]["project_revision"], 2);
        assert_eq!(value["checkpoints"][1]["name"], Value::Null);
        assert_eq!(value["regions"][0]["id"], "r1");
        assert_eq!(value["regions"][0]["feather"], 1.5);
        assert_eq!(
            value["regions"][0]["polygon"],
            serde_json::json!([[0.0, 0.0], [2.0, 0.0], [2.0, 1.0]])
        );
        assert!(value.get("blob").is_none() && value["image"].is_null());
    }

    #[test]
    fn image_は_current_とチェックポイントの絵を_png_で返す() {
        let current = handle(&get("/api/image", "cp=current"), &open, &FakeCodec);
        let first = handle(&get("/api/image", "cp=cp-0001"), &open, &FakeCodec);

        assert_eq!(current.content_type, "image/png");
        assert_eq!(current.body[2..], [0, 255, 0, 255, 0, 255, 0, 255]);
        assert_eq!(first.status, 200);
        assert_eq!(first.body[2..], [255, 0, 0, 255, 255, 0, 0, 255]);
    }

    #[test]
    fn diff_は変わった画素と両側の情報を返し_パスを含めない() {
        let response = handle(
            &get("/api/diff", "from=cp-0001&to=cp-0002"),
            &open,
            &FakeCodec,
        );
        let value = body(&response);

        assert_eq!(response.status, 200);
        assert_eq!(value["from"]["checkpoint_id"], "cp-0001");
        assert_eq!(value["to"]["project_revision"], 4);
        assert_eq!(value["changed_pixels"], 2);
        assert_eq!(
            value["bbox"],
            serde_json::json!({ "x": 0, "y": 0, "w": 2, "h": 1 })
        );
        assert_eq!(value["max_channel_diff"]["r"], 255);
        assert_eq!(value["size_changed"], false);
        assert!(value.get("images").is_none() && value.get("command").is_none());
    }

    #[test]
    fn diff_image_は種類ごとの比較画像を返し_おかしな種類は_400() {
        for kind in ["before", "after", "absdiff", "bbox"] {
            let response = handle(
                &get(
                    "/api/diff-image",
                    &format!("from=cp-0001&to=cp-0002&kind={kind}"),
                ),
                &open,
                &FakeCodec,
            );

            assert_eq!(response.status, 200, "{kind}");
            assert_eq!(response.content_type, "image/png", "{kind}");
        }
        let before = handle(
            &get("/api/diff-image", "from=cp-0001&to=cp-0002&kind=before"),
            &open,
            &FakeCodec,
        );
        let other = handle(
            &get("/api/diff-image", "from=cp-0001&to=cp-0002&kind=other"),
            &open,
            &FakeCodec,
        );

        assert_eq!(before.body[2..], [255, 0, 0, 255, 255, 0, 0, 255]);
        assert_eq!(other.status, 400);
    }

    #[test]
    fn 存在しないチェックポイントは_404() {
        for (path, query) in [
            ("/api/image", "cp=cp-0099"),
            ("/api/diff", "from=cp-0001&to=cp-0099"),
            ("/api/diff", "from=cp-0099&to=cp-0001"),
            ("/api/diff-image", "from=cp-0001&to=cp-0099&kind=bbox"),
        ] {
            let response = handle(&get(path, query), &open, &FakeCodec);

            assert_eq!(response.status, 404, "{path}?{query}");
            assert_eq!(body(&response)["error"]["kind"], "not_found");
        }
    }

    #[test]
    fn 足りない_重なった_おかしな文字の引数は_400() {
        for (path, query) in [
            ("/api/image", ""),
            ("/api/image", "cp="),
            ("/api/image", "cp"),
            ("/api/image", "cp=cp-0001&cp=current"),
            ("/api/image", "cp=../../etc/passwd"),
            ("/api/image", "cp=cp-0001%2f.."),
            ("/api/image", "cp=cp 0001"),
            ("/api/image", &format!("cp={}", "a".repeat(65))),
            ("/api/diff", "from=cp-0001"),
            ("/api/diff", "to=cp-0001"),
            ("/api/diff-image", "from=cp-0001&to=cp-0002"),
        ] {
            let response = handle(&get(path, query), &open, &FakeCodec);

            assert_eq!(response.status, 400, "{path}?{query}");
            assert_eq!(body(&response)["error"]["kind"], "invalid_input");
        }
    }

    #[test]
    fn 保存のエラーは種類ごとの状態になり_内部の事情は返さない() {
        let cases = [
            (Error::NotFound("プロジェクトがありません".to_string()), 404),
            (Error::Conflict("/secret/path のロック".to_string()), 409),
            (Error::HashMismatch("/secret/path の blob".to_string()), 500),
            (
                Error::Internal("/secret/path を読めません".to_string()),
                500,
            ),
        ];

        for (error, status) in cases {
            let fail = || Err::<MemorySource, Error>(error.clone());

            let response = handle(&get("/api/project", ""), &fail, &FakeCodec);

            assert_eq!(response.status, status);
            assert!(!String::from_utf8_lossy(&response.body).contains("/secret"));
        }
    }

    #[test]
    fn リクエストのたびに保存を開き直す() {
        let opened = Cell::new(0);
        let count = || {
            opened.set(opened.get() + 1);
            open()
        };

        let _ = handle(&get("/api/project", ""), &count, &FakeCodec);
        let _ = handle(&get("/api/image", "cp=current"), &count, &FakeCodec);

        assert_eq!(opened.get(), 2);
    }
}
