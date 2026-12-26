// 保存する JSON の形を決める。ここだけが、ファイルの中の名前（"seq" など）を知っている。
use paint_usecase::store::{FORMAT_VERSION, ImageRef, LogLine, Project};
// Value は、JSON の値を表す型。json! は、JSON を書いたとおりに作るマクロ。
use serde_json::{Value, json};

#[must_use]
/// ログの1行を JSON にする。先頭の "type" は、ヘッダ（header）か操作（op）かの印。
pub fn log_line_json(line: &LogLine) -> Value {
    match line {
        // Header { 名前, ... } のように、名前つきの値を取り出す。名前は、そのまま変数になる。
        LogLine::Header {
            app_version,
            format,
            input_blake3,
        } => json!({
            // json!({ "名前": 値 }) は、キーと値を並べる。キーの順は、出力では名前の順にそろう。
            "type": "header",
            "format": format,
            "app_version": app_version,
            "input_blake3": input_blake3,
        }),
        LogLine::Init { image, seq } => json!({
            "type": "op",
            "seq": seq,
            "op": "init",
            "image": image_json(image),
        }),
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

#[cfg(test)]
mod tests {
    // テストでは、作った JSON と、書いたとおりの json! を比べる。
    use super::{log_line_json, project_json};
    use paint_usecase::store::{ImageRef, LogLine, Project};
    use serde_json::json;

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
    fn プロジェクトは版と通し番号と画像の参照を持つ() {
        let project = Project {
            image: image(),
            last_seq: 1,
            project_revision: 1,
        };

        let value = project_json(&project);

        assert_eq!(
            value,
            json!({
                "format": 1, "project_revision": 1, "last_seq": 1,
                "image": {"blob": "abc", "width": 2, "height": 3}
            })
        );
    }
}
