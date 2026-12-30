// view の --bbox が絵からはみ出して切り詰めたときの警告（DESIGN §5 の「共通契約」）。切り詰めの判定は paint-usecase（view）、ここは標準エラーへの出し方だけを決める。
// use は、ほかの名前を使えるようにする。Bbox は --bbox の四角、BboxClip・BBOX_FORM は paint-usecase の切り詰めの知らせと値の形の説明、json! は JSON を書いたとおりに作るマクロ。
use paint_usecase::Bbox;
use paint_usecase::view::{BBOX_FORM, BboxClip};
use serde_json::json;

/// 切り詰めたとき（clip が Some）だけ、警告を標準エラーに JSON 1 行で出す。終了コードも標準出力も変えない。
pub fn warn_if_bbox_clipped(written: Bbox, clip: Option<&BboxClip>) {
    // if let Some(x) = 値 は、値があるときだけ中身を取り出して実行する。eprintln! は標準エラーに 1 行出す。
    if let Some(clip) = clip {
        eprintln!("{}", warning_json(written, clip));
    }
}

// 警告の 1 行。color_warning.rs と同じ形で、{"warning": {"kind", "message"}}。文には、書いた四角・絵の大きさ・切り詰めた後の四角・値の形を入れる。
fn warning_json(written: Bbox, clip: &BboxClip) -> String {
    let BboxClip {
        clipped,
        image_height,
        image_width,
    } = clip;

    json!({
        "warning": {
            "kind": "bbox_clipped",
            "message": format!(
                "--bbox {written} は絵（幅 {image_width}、高さ {image_height}）の右か下にはみ出しています。絵の中の {clipped} に切り詰めて切り出しました。{BBOX_FORM}"
            ),
        }
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::warning_json;
    use paint_usecase::Bbox;
    use paint_usecase::view::BboxClip;
    use serde_json::Value;

    #[test]
    fn 警告は種類と四角と絵の大きさと値の形を持つ_1行の_json() {
        let written = Bbox {
            h: 50,
            w: 50,
            x: 90,
            y: 10,
        };
        let clip = BboxClip {
            clipped: Bbox {
                h: 50,
                w: 10,
                x: 90,
                y: 10,
            },
            image_height: 80,
            image_width: 100,
        };

        let line = warning_json(written, &clip);

        assert!(!line.contains('\n'));
        let value: Value = serde_json::from_str(&line).expect("JSON");
        assert_eq!(value["warning"]["kind"], "bbox_clipped");
        let message = value["warning"]["message"].as_str().expect("文");
        assert!(message.contains("90,10,50,50") && message.contains("90,10,10,50"));
        assert!(message.contains("幅 100、高さ 80") && message.contains("右下の点ではありません"));
    }
}
