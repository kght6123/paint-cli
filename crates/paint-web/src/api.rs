// 読み取り API（GET /api/…）。paint-usecase の読み取りのユースケースだけを呼ぶ。書き込みや project_revision を変える呼び出しは使わない。
// リクエストのたびに、保存を開き直す（paint serve の本物は FsViewer で、ロックを取らない。書く paint の邪魔をしないし、書く paint に邪魔もされない）。
use crate::events::{Events, stream};
use crate::http::{Request, Response};
// paint-web は paint-usecase の読み取りのユースケースだけを使う。paint-infra は use しない（知らない）。
use paint_usecase::browse::snapshot_png;
use paint_usecase::codec::ImageCodec;
use paint_usecase::diff::{DiffInfo, DiffRequest, DiffSide, compare_checkpoints};
use paint_usecase::error::Error;
use paint_usecase::store::{Project, ProjectReader};
// Value は、JSON の値の型。json! は、JSON を書いた形のまま Value にするマクロ。
use serde_json::{Value, json};

// id（cp-0001 や current）に使える長さの上限。
// usize は、長さや個数を表す整数。
const MAX_ID_LEN: usize = 64;

/// /api/ の下の道に答える。エラーは JSON（存在しない cp は 404、引数の誤りは 400）。
#[must_use]
// <R: ProjectReader> は、型の引数（ジェネリクス）。「R は、読む約束 ProjectReader を満たす何かの型」。本物の FsReader でも、テストのメモリ上の偽物でも受けられる。
pub fn handle<R: ProjectReader>(
    request: &Request,
    // &impl Fn() -> Result<R, Error> は、「引数なしで呼ぶと、保存（R）か失敗を返す関数」を借りる。リクエストのたびに呼んで、保存を開き直す。
    open: &impl Fn() -> Result<R, Error>,
    // &impl ImageCodec は、画像の PNG の読み書きの約束を満たす何かを借りる（本物は paint-infra の PngCodec）。
    codec: &impl ImageCodec,
    // events は、SSE の設定（変更の監視を含む）を借りる。
    events: &Events,
) -> Response {
    // match は、値の形ごとに分ける。結果はどの腕も Result<Response, Error>。_ は、残り全部（知らない道は 404）。
    let answered = match request.path.as_str() {
        // /api/events は、イベントの流れ（SSE）の返事。Ok(...) は、成功の返事。流すのは、返事を書いたあと、接続ごとのスレッドの中（events.rs）。
        "/api/events" => stream(events),
        "/api/project" => project(open),
        "/api/image" => image(request, open, codec),
        "/api/diff" => diff(request, open, codec),
        "/api/diff-image" => diff_image(request, open, codec),
        _ => Err(Error::NotFound("その道はありません".to_string())),
    };

    // Result の unwrap_or_else(|error| 式) は、Ok ならその中身、Err のときだけクロージャで値を作る。ここは、失敗を、そのまま返事（JSON のエラー）にする。
    answered.unwrap_or_else(|error| error_response(&error))
}

// GET /api/project: project.json の要約（幅・高さ・版・チェックポイント・範囲）。
// open()? は、関数 open を呼んで、失敗ならここで終える（? は error.rs で説明済み）。そのあとの .read_project() で project.json を読む。
fn project<R: ProjectReader>(open: &impl Fn() -> Result<R, Error>) -> Result<Response, Error> {
    let project = open()?.read_project()?;

    Ok(Response::json(&project_json(&project)))
}

// GET /api/image?cp=<id|current>: その時点の絵を PNG で。
// 1 つの道に 1 つの関数。引数は、リクエストと、保存を開く関数と、PNG の約束。
fn image<R: ProjectReader>(
    request: &Request,
    open: &impl Fn() -> Result<R, Error>,
    codec: &impl ImageCodec,
) -> Result<Response, Error> {
    // param は、問い合わせ（cp=…）から値を 1 つ取り出す関数（下に定義）。失敗（引数の誤り）は ? でそのまま返し、400 になる。
    let which = param(&request.query, "cp")?;
    // &open()? は、開いた保存を、その場で借りて渡す（式の終わりで捨てられる。FsViewer はロックを取らないので、外れるものは無い）。
    let exported = snapshot_png(&open()?, codec, which)?;

    Ok(Response::png(exported.png))
}

// GET /api/diff?from=<cp>&to=<cp>: 既存の diff の JSON。比較画像のパスは含めない（画像は /api/diff-image）。何も書かない。
// compare_checkpoints は、2 つのチェックポイントを比べるだけで、何も書かない（記録の約束を受け取らない）。.paint/diffs/ は作らない。
fn diff<R: ProjectReader>(
    request: &Request,
    open: &impl Fn() -> Result<R, Error>,
    codec: &impl ImageCodec,
) -> Result<Response, Error> {
    // ? が 3 つ並ぶ。保存を開く・リクエストを読む・比べる、のどれが失敗しても、その場で Err を返す。
    let compared = compare_checkpoints(&open()?, codec, &diff_request(request)?)?;

    Ok(Response::json(&diff_json(&compared.info)))
}

// GET /api/diff-image?from=<cp>&to=<cp>&kind=before|after|absdiff|bbox: 比較画像 1 枚を PNG で。
fn diff_image<R: ProjectReader>(
    request: &Request,
    open: &impl Fn() -> Result<R, Error>,
    codec: &impl ImageCodec,
) -> Result<Response, Error> {
    // kind は、返す画像の種類（before・after・absdiff・bbox）。
    let kind = param(&request.query, "kind")?;
    let compared = compare_checkpoints(&open()?, codec, &diff_request(request)?)?;
    // match の結果（PNG のバイト列）を png に入れる。"before" => ... のように、文字と比べて腕を選ぶ。
    let png = match kind {
        "before" => compared.pngs.before,
        "after" => compared.pngs.after,
        "absdiff" => compared.pngs.absdiff,
        "bbox" => compared.pngs.bbox,
        // 残り全部（知らない kind）は、return Err(...) で関数を終える。return は、match の値にならずに抜ける。
        _ => {
            return Err(Error::InvalidInput(
                "kind は before・after・absdiff・bbox のどれかにしてください".to_string(),
            ));
        }
    };

    Ok(Response::png(png))
}

// Result<DiffRequest, Error> の中で、param(...)? を 2 回使う。to_string() は、借りた文字から持ち主のある String を作る。
fn diff_request(request: &Request) -> Result<DiffRequest, Error> {
    Ok(DiffRequest {
        from: param(&request.query, "from")?.to_string(),
        to: param(&request.query, "to")?.to_string(),
    })
}

// 問い合わせの 1 つの値。ちょうど 1 回あり、英数字・_・- だけの短い文字のときだけ通す（%エンコードや .. は、そもそも通さない）。
// <'a> は、ライフタイムの名前。戻り値の &'a str は「query を借りた部分」で、query が生きている間だけ使える（複製しない）。
fn param<'a>(query: &'a str, name: &str) -> Result<&'a str, Error> {
    // split('&') は & で区切る。filter_map(|pair| pair.split_once('=')) は、= を含む組だけ、(名前, 値) に分けて集める（含まなければ捨てる）。filter(|(key, _)| *key == name) は名前が合うものだけ。map(|(_, value)| value) は値だけ取り出す。まだ使わず、順に取り出せる道具（イテレータ）のまま持つ。
    let mut values = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(key, _)| *key == name)
        .map(|(_, value)| value);
    // next() は、次の 1 つを取り出す（無ければ None）。(Some(値), None) は、「1 つ目があって、2 つ目が無い」＝ちょうど 1 回、の形。ほかの形（0 回・2 回以上）は else に進んで、引数の誤りにする。
    let (Some(value), None) = (values.next(), values.next()) else {
        return Err(Error::InvalidInput(format!(
            "{name} を 1 つだけ付けてください"
        )));
    };
    // && でつないだ 3 つの条件。bytes().all(...) は、全部のバイトが英数字か _ か - か（b'_' はバイトの文字）。% や . や / を含めないので、%エンコードや .. は通らない。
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
// usecase の Error の形ごとに、状態と JSON を決める。match は全部の形を書く（書き忘れるとコンパイルが通らない）。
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

// json!({ ... }) の中の iter().map(|checkpoint| json!({ ... })).collect::<Vec<_>>() は、並びの 1 つずつを JSON にして、Vec に集める（::<Vec<_>> は集める先の型の指定）。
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
            // |&(x, y)| は、(x, y) の組を、借りた形から分けて受け取る（& は、借りた組の中身を取り出す）。json!([x, y]) は、2 つの数の配列。
            "polygon": region.polygon.iter().map(|&(x, y)| json!([x, y])).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

// paint diff の JSON と同じ項目（比較画像のパスの images と、command は除く）。
// paint diff の JSON と同じ形（infra の diff_json は、paint-web からは使えないので、同じ形を作っている）。[u8; 4] の max_channel_diff は、max[0]（赤）〜 max[3]（透明度）で読む。
fn diff_json(info: &DiffInfo) -> Value {
    let max = info.max_channel_diff;

    json!({
        "from": side_json(&info.from),
        "to": side_json(&info.to),
        "project_revision": info.project_revision,
        "size_changed": info.from.width != info.to.width || info.from.height != info.to.height,
        "canvas": { "width": info.canvas_width, "height": info.canvas_height },
        "changed_pixels": info.changed_pixels,
        // Option の map は、Some なら { x, y, w, h } に変え、None（差が無い）は JSON の null になる。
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

// 片側のチェックポイントの情報。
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
    // テストでは、上の部分を super から使う。crate::testing は、テスト用の部品（メモリ上の保存）。
    use super::handle;
    use crate::testing::{FakeCodec, MemorySource, events, get};
    use paint_usecase::error::Error;
    use serde_json::Value;
    // Cell は、借りたままでも中身を書き換えられる入れ物。呼ばれた回数を数えるのに使う。
    use std::cell::Cell;

    fn open() -> Result<MemorySource, Error> {
        Ok(MemorySource::sample())
    }

    // serde_json::from_slice は、バイトを JSON の値にする。value["width"] のように、[ ] で項目を取り出す。
    fn body(response: &crate::http::Response) -> Value {
        serde_json::from_slice(&response.body).expect("本文は JSON")
    }

    #[test]
    // assert_eq!(value["checkpoints"][1]["name"], Value::Null) は、名前が無い（null）ことを確かめる。
    fn project_は幅と高さと版とチェックポイントと範囲を返す() {
        let response = handle(&get("/api/project", ""), &open, &FakeCodec, &events());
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
        let current = handle(
            &get("/api/image", "cp=current"),
            &open,
            &FakeCodec,
            &events(),
        );
        let first = handle(
            &get("/api/image", "cp=cp-0001"),
            &open,
            &FakeCodec,
            &events(),
        );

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
            &events(),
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
    // serde_json::json!(["r1"]) は、JSON の配列を作って比べる。value["to"]["checkpoint_id"] のように [ ] で JSON の項目を取り出す（api.rs の上のテストで説明済み）。
    fn diff_は_current_を比べる側に使え_現在の版と絵と範囲を返す() {
        let response = handle(
            &get("/api/diff", "from=cp-0001&to=current"),
            &open,
            &FakeCodec,
            &events(),
        );
        let value = body(&response);

        assert_eq!(response.status, 200);
        assert_eq!(value["from"]["checkpoint_id"], "cp-0001");
        assert_eq!(value["to"]["checkpoint_id"], "current");
        assert_eq!(value["to"]["project_revision"], 4);
        assert_eq!(value["changed_pixels"], 2);
        assert_eq!(value["regions"]["added"], serde_json::json!(["r1"]));
        assert!(value.get("images").is_none());
    }

    #[test]
    // after.body[2..] は、偽の PNG の先頭 2 バイトを除いた画素（上のテストで説明済み）。
    fn diff_image_も_current_を受け_現在の絵を後ろの画像にする() {
        let after = handle(
            &get("/api/diff-image", "from=cp-0001&to=current&kind=after"),
            &open,
            &FakeCodec,
            &events(),
        );
        let before = handle(
            &get("/api/diff-image", "from=current&to=cp-0001&kind=before"),
            &open,
            &FakeCodec,
            &events(),
        );

        assert_eq!(after.status, 200);
        assert_eq!(after.body[2..], [0, 255, 0, 255, 0, 255, 0, 255]);
        assert_eq!(before.body[2..], [0, 255, 0, 255, 0, 255, 0, 255]);
    }

    #[test]
    // "current" との比べは、大文字小文字を区別する文字の一致（==）。Current は、ただの存在しない id なので、find が NotFound にして 404 になる。
    fn 大文字の_current_は現在ではなく_存在しない_id_として_404() {
        for (path, query) in [
            ("/api/diff", "from=cp-0001&to=Current"),
            ("/api/diff", "from=CURRENT&to=cp-0001"),
            ("/api/diff-image", "from=cp-0001&to=Current&kind=after"),
        ] {
            let response = handle(&get(path, query), &open, &FakeCodec, &events());

            assert_eq!(response.status, 404, "{path}?{query}");
            assert_eq!(body(&response)["error"]["kind"], "not_found");
        }
    }

    #[test]
    // 空白は %20 か +（query の中の空白の書き方）か、そのままの空白で届く。param は英数字・_・- だけを通すので、% も + も空白も、usecase に届く前に 400 になる。
    fn 末尾に空白の付いた_current_は文字の検査で_400() {
        for (path, query) in [
            ("/api/diff", "from=cp-0001&to=current%20"),
            ("/api/diff", "from=cp-0001&to=current+"),
            ("/api/diff", "from=cp-0001&to=current "),
            ("/api/diff-image", "from=current%20&to=cp-0001&kind=before"),
        ] {
            let response = handle(&get(path, query), &open, &FakeCodec, &events());

            assert_eq!(response.status, 400, "{path}?{query}");
            assert_eq!(body(&response)["error"]["kind"], "invalid_input");
        }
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
                &events(),
            );

            assert_eq!(response.status, 200, "{kind}");
            assert_eq!(response.content_type, "image/png", "{kind}");
        }
        let before = handle(
            &get("/api/diff-image", "from=cp-0001&to=cp-0002&kind=before"),
            &open,
            &FakeCodec,
            &events(),
        );
        let other = handle(
            &get("/api/diff-image", "from=cp-0001&to=cp-0002&kind=other"),
            &open,
            &FakeCodec,
            &events(),
        );

        assert_eq!(before.body[2..], [255, 0, 0, 255, 255, 0, 0, 255]);
        assert_eq!(other.status, 400);
    }

    #[test]
    // for (path, query) in [ ... ] は、組の配列を順に取り出す。(a, b) の形で 2 つの変数に分けて受け取る。
    fn 存在しないチェックポイントは_404() {
        for (path, query) in [
            ("/api/image", "cp=cp-0099"),
            ("/api/diff", "from=cp-0001&to=cp-0099"),
            ("/api/diff", "from=cp-0099&to=cp-0001"),
            ("/api/diff-image", "from=cp-0001&to=cp-0099&kind=bbox"),
        ] {
            let response = handle(&get(path, query), &open, &FakeCodec, &events());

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
            let response = handle(&get(path, query), &open, &FakeCodec, &events());

            assert_eq!(response.status, 400, "{path}?{query}");
            assert_eq!(body(&response)["error"]["kind"], "invalid_input");
        }
    }

    #[test]
    // let fail = || Err::<MemorySource, Error>(...) は、呼ぶと必ず失敗するクロージャ。Err::<A, B> の <A, B> は、型の指定（成功の型 A、失敗の型 B）。error.clone() は複製。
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

            let response = handle(&get("/api/project", ""), &fail, &FakeCodec, &events());

            assert_eq!(response.status, status);
            assert!(!String::from_utf8_lossy(&response.body).contains("/secret"));
        }
    }

    #[test]
    // let count = || { ... } は、呼ぶたびに数を 1 増やして保存を開く関数。回数が 2 になれば、リクエストごとに開き直している。
    fn リクエストのたびに保存を開き直す() {
        let opened = Cell::new(0);
        let count = || {
            opened.set(opened.get() + 1);
            open()
        };

        let _ = handle(&get("/api/project", ""), &count, &FakeCodec, &events());
        let _ = handle(
            &get("/api/image", "cp=current"),
            &count,
            &FakeCodec,
            &events(),
        );

        assert_eq!(opened.get(), 2);
    }
}
