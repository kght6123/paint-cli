use paint_usecase::store::{FORMAT_VERSION, ImageRef, LogLine, Project};
use serde_json::{Value, json};

#[must_use]
pub fn log_line_json(line: &LogLine) -> Value {
    match line {
        LogLine::Header {
            app_version,
            format,
            input_blake3,
        } => json!({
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
pub fn project_json(project: &Project) -> Value {
    json!({
        "format": FORMAT_VERSION,
        "project_revision": project.project_revision,
        "last_seq": project.last_seq,
        "image": image_json(&project.image),
    })
}

fn image_json(image: &ImageRef) -> Value {
    json!({
        "blob": image.blob,
        "width": image.width,
        "height": image.height,
    })
}

#[cfg(test)]
mod tests {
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
