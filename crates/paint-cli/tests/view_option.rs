// --view（Phase 3 の 2）を、本物の paint で確かめる。E4「同じ場所を絵の座標で書いたときと、同じ範囲と同じ絵になる」。
// 絵は 40×30。view は vp-0001（bbox 10,5,20,10・倍率 2。原点 (10,5)）なので、絵の座標 = (10,5) + view の座標 ÷ 2。
// 同じ操作を、片方は --view で、もう片方は絵の座標で書き、標準出力・ログ・書き出した絵が 1 バイトも違わないことを見る。
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

// view の画像での座標を、絵の座標に直すと、ここに書いた絵の座標になる（原点 (10,5)、倍率 2）。
// 範囲 r1 の多角形（絵の座標）。
const REGION: &str = "12,8 22,8 22,13 12,13";

// 空の一時フォルダ。Drop で片付ける。
struct Workdir(PathBuf);

impl Workdir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("paint-view-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap_or_else(|error| panic!("作れません: {error}"));
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn paint(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_paint"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap_or_else(|error| panic!("paint を起動できません: {error}"))
    }

    // 書き出した絵（PNG のバイト列）。
    fn exported(&self) -> Vec<u8> {
        let output = self.paint(&["export", "out.png"]);
        assert_eq!(output.status.code(), Some(0), "export が失敗");
        fs::read(self.file("out.png")).unwrap_or_else(|error| panic!("読めません: {error}"))
    }

    fn log(&self) -> String {
        fs::read_to_string(self.file(".paint/log.ndjson"))
            .unwrap_or_else(|error| panic!("ログを読めません: {error}"))
    }
}

impl Drop for Workdir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_png(path: &Path, width: u32, height: u32, pixels: &[u8]) {
    let file = fs::File::create(path).unwrap_or_else(|error| panic!("作れません: {error}"));
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .unwrap_or_else(|error| panic!("ヘッダを書けません: {error}"));
    writer
        .write_image_data(pixels)
        .unwrap_or_else(|error| panic!("画素を書けません: {error}"));
}

// width×height の、場所ごとに色が違う画素。
fn pattern(width: u32, height: u32, seed: u32) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let red = u8::try_from((x * 6 + seed) % 256).unwrap_or(0);
            let green = u8::try_from((y * 8 + seed * 3) % 256).unwrap_or(0);
            pixels.extend_from_slice(&[red, green, 100, 255]);
        }
    }
    pixels
}

// 絵（40×30）と view（vp-0001）と範囲 r1 と、貼る外の PNG（source.png、6×4）がある状態。view のあとに r1 を足すので、絵が変わったあとも view が使えることも見ている。
fn prepared(label: &str) -> Workdir {
    let dir = Workdir::new(label);
    write_png(&dir.file("in.png"), 40, 30, &pattern(40, 30, 0));
    write_png(&dir.file("source.png"), 6, 4, &pattern(6, 4, 90));
    for args in [
        vec!["init", "--from", "in.png"],
        vec!["view", "--bbox", "10,5,20,10", "--scale", "2"],
        vec!["region", "add", "--polygon", REGION, "--feather", "1"],
    ] {
        assert_eq!(dir.paint(&args).status.code(), Some(0), "{args:?}");
    }
    dir
}

// view の座標で書いた操作と、絵の座標で書いた操作が、同じ標準出力・同じログ・同じ絵になることを確かめる。
fn assert_same(label: &str, view_args: &[&str], canvas_args: &[&str]) {
    let with_view = prepared(&format!("{label}-v"));
    let canvas = prepared(&format!("{label}-c"));
    let before = with_view.exported();

    let a = with_view.paint(view_args);
    let b = canvas.paint(canvas_args);

    assert_eq!(
        a.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&a.stderr)
    );
    assert_eq!(
        b.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&b.stderr)
    );
    assert_eq!(a.stdout, b.stdout, "標準出力が違う");
    assert_eq!(with_view.log(), canvas.log(), "ログが違う");
    assert_eq!(with_view.exported(), canvas.exported(), "絵が違う");
    if view_args[0] != "pick" && !view_args.contains(&"--dry-run") && view_args[0] != "region" {
        assert_ne!(with_view.exported(), before, "絵が変わっていない");
    }
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("標準出力は JSON ではありません: {error}"))
}

fn error_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stderr)
        .unwrap_or_else(|error| panic!("標準エラーは JSON ではありません: {error}"))
}

// .paint の中を (名前, 中身) の一覧にする。前後で比べて、何も変わっていないことを見る。
fn snapshot(dir: &Workdir) -> Vec<(String, Vec<u8>)> {
    let mut entries = Vec::new();
    let mut stack = vec![dir.file(".paint")];
    while let Some(path) = stack.pop() {
        for entry in fs::read_dir(&path).unwrap_or_else(|error| panic!("読めません: {error}"))
        {
            let entry = entry.unwrap_or_else(|error| panic!("読めません: {error}"));
            if entry.path().is_dir() {
                stack.push(entry.path());
            } else {
                let bytes = fs::read(entry.path()).unwrap_or_default();
                entries.push((entry.path().display().to_string(), bytes));
            }
        }
    }
    entries.sort();
    entries
}

// --view を付けた各コマンドの引数（view の id は最後に足す）。
fn view_commands() -> Vec<Vec<&'static str>> {
    vec![
        vec![
            "region",
            "add",
            "--polygon",
            "4,6 24,6 24,16",
            "--feather",
            "0",
        ],
        vec![
            "stroke",
            "--points",
            "4,4 20,10",
            "--width",
            "3",
            "--color",
            "#ff0000",
            "--feather",
            "0",
        ],
        vec![
            "smudge",
            "--points",
            "4,6 24,6",
            "--width",
            "4",
            "--strength",
            "0.5",
        ],
        vec![
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "4,6",
            "--end",
            "24,16",
        ],
        vec![
            "clone", "--region", "r1", "--source", "2,2", "--dest", "10,8",
        ],
        vec![
            "patch", "--region", "r1", "--from", "self", "--offset", "-6,4",
        ],
        vec![
            "patch",
            "--region",
            "r1",
            "--from",
            "external",
            "--path",
            "source.png",
            "--place",
            "4,6,10,6",
        ],
        vec!["pick", "8,6"],
    ]
}

#[test]
fn region_add_は_view_の座標でも絵の座標と同じ範囲になる() {
    assert_same(
        "region",
        &[
            "region",
            "add",
            "--polygon",
            "4,6 24,6 24,16 4,16",
            "--feather",
            "1.5",
            "--view",
            "vp-0001",
        ],
        &[
            "region",
            "add",
            "--polygon",
            "12,8 22,8 22,13 12,13",
            "--feather",
            "1.5",
        ],
    );
}

#[test]
fn region_add_の_smooth_も_view_の座標でも絵の座標と同じ範囲になる() {
    assert_same(
        "smooth",
        &[
            "region",
            "add",
            "--polygon",
            "4,6 24,6 24,16 4,16",
            "--feather",
            "0",
            "--smooth",
            "--view",
            "vp-0001",
        ],
        &[
            "region",
            "add",
            "--polygon",
            "12,8 22,8 22,13 12,13",
            "--feather",
            "0",
            "--smooth",
        ],
    );
}

#[test]
fn stroke_は位置だけ直し太さとぼかしは絵の画素のまま書く() {
    assert_same(
        "stroke",
        &[
            "stroke",
            "--points",
            "4,4 20,10 36,4",
            "--width",
            "3,5",
            "--color",
            "#ff0000",
            "--feather",
            "0.5",
            "--view",
            "vp-0001",
        ],
        &[
            "stroke",
            "--points",
            "12,7 20,10 28,7",
            "--width",
            "3,5",
            "--color",
            "#ff0000",
            "--feather",
            "0.5",
        ],
    );
}

#[test]
fn smudge_は_view_の座標でも絵の座標と同じ絵になる() {
    assert_same(
        "smudge",
        &[
            "smudge",
            "--points",
            "4,6 24,6",
            "--width",
            "4",
            "--strength",
            "0.5",
            "--view",
            "vp-0001",
        ],
        &[
            "smudge",
            "--points",
            "12,8 22,8",
            "--width",
            "4",
            "--strength",
            "0.5",
        ],
    );
}

#[test]
fn gradient_は_view_の座標でも絵の座標と同じ絵になる() {
    assert_same(
        "gradient",
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "4,6",
            "--end",
            "24,16",
            "--shape",
            "radial",
            "--view",
            "vp-0001",
        ],
        &[
            "gradient",
            "--region",
            "r1",
            "--colors",
            "#ff0000 #0000ff",
            "--start",
            "12,8",
            "--end",
            "22,13",
            "--shape",
            "radial",
        ],
    );
}

#[test]
fn clone_は_view_の座標でも絵の座標と同じ絵になる() {
    assert_same(
        "clone",
        &[
            "clone", "--region", "r1", "--source", "2,2", "--dest", "10,8", "--rotate", "30",
            "--view", "vp-0001",
        ],
        &[
            "clone", "--region", "r1", "--source", "11,6", "--dest", "15,9", "--rotate", "30",
        ],
    );
}

#[test]
// 差 (-5,3) は倍率 2 で割って (-2.5,1.5)。四捨五入（0 から遠いほうへ）で (-3,2)。
fn patch_self_の_offset_は倍率で割って四捨五入する() {
    assert_same(
        "patch-self",
        &[
            "patch", "--region", "r1", "--from", "self", "--offset", "-5,3", "--view", "vp-0001",
        ],
        &[
            "patch", "--region", "r1", "--from", "self", "--offset", "-3,2",
        ],
    );
}

#[test]
// 左上 (5,6) は (12.5,8) → (13,8)。幅と高さ (9,5) は (4.5,2.5) → (5,3)。
fn patch_external_の_place_は左上を直し幅と高さを倍率で割って四捨五入する() {
    assert_same(
        "patch-external",
        &[
            "patch",
            "--region",
            "r1",
            "--from",
            "external",
            "--path",
            "source.png",
            "--place",
            "5,6,9,5",
            "--view",
            "vp-0001",
        ],
        &[
            "patch",
            "--region",
            "r1",
            "--from",
            "external",
            "--path",
            "source.png",
            "--place",
            "13,8,5,3",
        ],
    );
}

#[test]
// (9,7) は (14.5,8.5)。切り下げて (14,8)。
fn pick_は絵の座標に直して切り下げる() {
    assert_same(
        "pick",
        &["pick", "9,7", "--view", "vp-0001"],
        &["pick", "14,8"],
    );
    assert_same(
        "pick-exact",
        &["pick", "8,6", "--view", "vp-0001"],
        &["pick", "14,8"],
    );
}

#[test]
fn pick_は絵の座標が負になる点を終了コード2で断り画素_0_の色を返さない() {
    let dir = prepared("pick-negative");
    // 余白は画像の端で切り詰められるので、paint が書く原点は負にならない。負の原点は、記録を手で書き換えて作る。
    assert_eq!(
        dir.paint(&[
            "view",
            "--bbox",
            "0,0,10,10",
            "--scale",
            "1",
            "--context-pad",
            "5"
        ])
        .status
        .code(),
        Some(0)
    );
    let record = dir.file(".paint/views/vp-0002.json");
    let mut json: Value =
        serde_json::from_slice(&fs::read(&record).expect("記録を読める")).expect("記録は JSON");
    assert_eq!(json["origin"], serde_json::json!({ "x": 0, "y": 0 }));
    json["origin"] = serde_json::json!({ "x": -5, "y": -5 });
    fs::write(&record, serde_json::to_vec(&json).expect("書ける")).expect("記録を書ける");
    let before = snapshot(&dir);

    // vp-0002 の (0,0)・(4,9)・(9,4) は、絵の (-5,-5)・(-1,4)・(4,-1)。どちらかの軸が負なら外。
    for point in ["0,0", "4,9", "9,4"] {
        let output = dir.paint(&["pick", point, "--view", "vp-0002"]);

        assert_eq!(output.status.code(), Some(2), "{point}");
        assert!(output.stdout.is_empty(), "{point}");
        assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
    }
    // 絵の中に直る点（絵の (0,0)）は取れる。
    let inside = dir.paint(&["pick", "5,5", "--view", "vp-0002"]);
    assert_eq!(inside.status.code(), Some(0));
    assert_eq!(stdout_json(&inside)["x"], 0);

    assert_eq!(snapshot(&dir), before);
}

#[test]
fn view_を付けても_dry_run_は何も書かず絵の座標の_bbox_を返す() {
    let dir = prepared("dry-run");
    let canvas = prepared("dry-run-c");
    let before = snapshot(&dir);

    let a = dir.paint(&[
        "stroke",
        "--points",
        "4,4 20,10",
        "--width",
        "3",
        "--color",
        "#ff0000",
        "--feather",
        "0",
        "--dry-run",
        "--view",
        "vp-0001",
    ]);
    let b = canvas.paint(&[
        "stroke",
        "--points",
        "12,7 20,10",
        "--width",
        "3",
        "--color",
        "#ff0000",
        "--feather",
        "0",
        "--dry-run",
    ]);

    assert_eq!(a.status.code(), Some(0));
    assert_eq!(a.stdout, b.stdout);
    assert_eq!(snapshot(&dir), before);
}

#[test]
fn view_を付けても_expected_revision_が違えば終了コード4で何も書かない() {
    let dir = prepared("revision");
    let before = snapshot(&dir);

    let output = dir.paint(&[
        "stroke",
        "--points",
        "4,4 20,10",
        "--width",
        "3",
        "--color",
        "#ff0000",
        "--feather",
        "0",
        "--expected-revision",
        "99",
        "--view",
        "vp-0001",
    ]);

    assert_eq!(output.status.code(), Some(4));
    assert_eq!(snapshot(&dir), before);
}

#[test]
fn 無い_id_と_vp_数字でない_id_は終了コード3で何も書かない() {
    let dir = prepared("missing");
    let before = snapshot(&dir);

    for id in [
        "vp-0009",
        "vp-1",
        "vp-",
        "vp-x",
        "VP-0001",
        "vp-0001.json",
        "../views/vp-0001",
        "vp-99999999999999999999",
    ] {
        for mut args in view_commands() {
            args.extend(["--view", id]);
            let output = dir.paint(&args);

            assert_eq!(output.status.code(), Some(3), "{args:?}");
            assert_eq!(error_json(&output)["error"]["kind"], "not_found");
        }
    }

    assert_eq!(snapshot(&dir), before);
}

#[test]
fn view_の記録が壊れていれば終了コード1で何も書かない() {
    let broken = [
        "これは JSON ではありません",
        r#"{"origin":{"x":10,"y":5},"scale_x":0,"scale_y":2}"#,
        r#"{"origin":{"x":10,"y":5},"scale_x":-2,"scale_y":2}"#,
        r#"{"origin":{"x":10,"y":5},"scale_y":2}"#,
        r#"{"origin":{"x":"10","y":5},"scale_x":2,"scale_y":2}"#,
        r#"{"scale_x":2,"scale_y":2}"#,
    ];

    for record in broken {
        let dir = prepared("broken");
        fs::write(dir.file(".paint/views/vp-0001.json"), record)
            .unwrap_or_else(|error| panic!("書けません: {error}"));
        let before = snapshot(&dir);

        for mut args in view_commands() {
            args.extend(["--view", "vp-0001"]);
            let output = dir.paint(&args);

            assert_eq!(output.status.code(), Some(1), "{record} {args:?}");
            assert_eq!(error_json(&output)["error"]["kind"], "internal");
        }

        assert_eq!(snapshot(&dir), before);
    }
}

#[test]
fn place_の幅か高さが四捨五入で_0_になれば終了コード2で何も書かない() {
    let dir = prepared("zero");
    // 倍率 4 の view（vp-0002）。幅 1 は 0.25 で、四捨五入すると 0。
    assert_eq!(
        dir.paint(&["view", "--bbox", "10,5,10,5", "--scale", "4"])
            .status
            .code(),
        Some(0)
    );
    let before = snapshot(&dir);

    for place in ["4,6,1,8", "4,6,8,1"] {
        let output = dir.paint(&[
            "patch",
            "--region",
            "r1",
            "--from",
            "external",
            "--path",
            "source.png",
            "--place",
            place,
            "--view",
            "vp-0002",
        ]);

        assert_eq!(output.status.code(), Some(2), "{place}");
        assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
    }

    assert_eq!(snapshot(&dir), before);
}

#[test]
fn view_を付けた操作のログには_view_の記録が入らず絵の座標だけが書かれる() {
    let dir = prepared("log");

    let output = dir.paint(&[
        "stroke",
        "--points",
        "4,4 20,10",
        "--width",
        "3",
        "--color",
        "#ff0000",
        "--feather",
        "0",
        "--view",
        "vp-0001",
    ]);

    assert_eq!(output.status.code(), Some(0));
    let last = dir
        .log()
        .lines()
        .last()
        .map(ToString::to_string)
        .unwrap_or_default();
    let line: Value = serde_json::from_str(&last).unwrap_or_default();
    assert_eq!(
        line["points"],
        serde_json::json!([[12.0, 7.0], [20.0, 10.0]])
    );
    assert!(!last.contains("view") && !last.contains("vp-"), "{last}");
    assert_eq!(stdout_json(&output)["command"], "stroke");
}

#[test]
fn apply_の操作には_view_を書けず終了コード2で何も書かない() {
    let dir = prepared("apply");
    let before = snapshot(&dir);
    let ops = [
        r##"{"op":"stroke","view":"vp-0001","points":[[4,4],[20,10]],"widths":[3],"color":"#ff0000","feather":0}"##,
        r#"{"op":"region_add","view":"vp-0001","region":{"polygon":[[0,0],[5,0],[5,5]],"feather":0}}"#,
    ];

    for op in ops {
        fs::write(dir.file("ops.ndjson"), format!("{op}\n"))
            .unwrap_or_else(|error| panic!("書けません: {error}"));
        let output = dir.paint(&["apply", "ops.ndjson"]);

        assert_eq!(output.status.code(), Some(2), "{op}");
    }

    assert_eq!(snapshot(&dir), before);
}

#[test]
fn 全部の対象のコマンドの_help_に_view_の説明と例がある() {
    let dir = Workdir::new("help");
    let commands = [
        vec!["region", "add"],
        vec!["stroke"],
        vec!["smudge"],
        vec!["gradient"],
        vec!["clone"],
        vec!["patch"],
        vec!["pick"],
    ];

    for mut args in commands {
        args.push("--help");
        let output = dir.paint(&args);
        let text = String::from_utf8_lossy(&output.stdout).to_string();

        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert!(text.contains("--view <view の id>"), "{args:?}");
        assert!(text.contains("例 vp-0003"), "{args:?}");
    }
}

#[test]
fn view_で書いた操作のログは_view_の記録なしで空のフォルダに再生でき同じ絵になる() {
    let original = prepared("replay-original");
    let empty = Workdir::new("replay-empty");
    for args in view_commands()
        .into_iter()
        .filter(|args| !matches!(args[0], "pick" | "region"))
    {
        let mut args = args;
        args.extend(["--view", "vp-0001"]);
        assert_eq!(original.paint(&args).status.code(), Some(0), "{args:?}");
    }
    fs::copy(original.file(".paint/log.ndjson"), empty.file("log.ndjson"))
        .unwrap_or_else(|error| panic!("複製できません: {error}"));
    let name = original.0.file_name().unwrap_or_default().to_string_lossy();
    let blobs = format!("../{name}/.paint/blobs");

    let output = empty.paint(&["apply", "log.ndjson", "--blobs", &blobs]);

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(empty.exported(), original.exported());
    assert!(!empty.file(".paint/views").exists());
}
