// stroke と smudge の --region（Phase 3 の 4）を、本物の paint で確かめる。E1。
// 絵は 40×30。範囲 r1 は、特に書かなければ x 10〜30、y 5〜25 の四角（ぼかしなし）。
// 「濃さが全部 1 の範囲」は、絵を全部覆う大きな四角（WHOLE）で作る。
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const WIDTH: usize = 40;
const HEIGHT: usize = 30;
// 絵より大きい四角。どの画素も被覆率が 1 になる。
const WHOLE: &str = "-5,-5 45,-5 45,35 -5,35";
const INNER: &str = "10,5 30,5 30,25 10,25";
const GRAY: [u8; 4] = [120, 120, 120, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
// apply に渡す、範囲の追加と、範囲つきの stroke と smudge と、範囲なしの stroke と smudge。
const OPS: &str = r##"{"op":"region_add","region":{"polygon":[[10,5],[30,5],[30,25],[10,25]],"feather":2}}
{"op":"stroke","points":[[4,6],[14,22],[30,8],[36,24]],"widths":[1,7,2],"color":"#ff000080","feather":1.5,"region":"r1"}
{"op":"smudge","points":[[3,8],[14,20],[30,10],[37,22]],"width":9,"strength":0.8,"region":"r1"}
{"op":"stroke","points":[[2,28],[36,28]],"widths":[3],"color":"#0000ff","feather":0}
{"op":"smudge","points":[[3,26],[37,28]],"width":5,"strength":0.6}
"##;

struct Workdir(PathBuf);

impl Workdir {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("paint-region-{label}-{}", std::process::id()));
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

    // 成功を確かめて、標準出力の JSON を返す。
    fn ran(&self, args: &[&str]) -> Value {
        let output = self.paint(args);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("標準出力は JSON ではありません: {error}"))
    }

    // 書き出した絵の画素（RGBA の並び）。
    fn pixels(&self) -> Vec<u8> {
        self.ran(&["export", "out.png"]);
        read_png(&self.file("out.png"))
    }

    fn log(&self) -> String {
        fs::read_to_string(self.file(".paint/log.ndjson"))
            .unwrap_or_else(|error| panic!("ログを読めません: {error}"))
    }

    // .paint の中身（views は除く）。
    fn snapshot(&self) -> Vec<(String, Vec<u8>)> {
        let mut entries = Vec::new();
        let mut stack = vec![self.file(".paint")];
        while let Some(path) = stack.pop() {
            for entry in fs::read_dir(&path).unwrap_or_else(|error| panic!("読めません: {error}"))
            {
                let entry = entry.unwrap_or_else(|error| panic!("読めません: {error}"));
                if entry.path().is_dir() {
                    stack.push(entry.path());
                } else if !entry.path().to_string_lossy().contains("views") {
                    let bytes = fs::read(entry.path()).unwrap_or_default();
                    let name = entry
                        .path()
                        .strip_prefix(&self.0)
                        .unwrap_or(&entry.path())
                        .display()
                        .to_string();
                    entries.push((name, bytes));
                }
            }
        }
        entries.sort();
        entries
    }
}

impl Drop for Workdir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_png(path: &Path, pixels: &[u8]) {
    let file = fs::File::create(path).unwrap_or_else(|error| panic!("作れません: {error}"));
    let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .unwrap_or_else(|error| panic!("ヘッダを書けません: {error}"));
    writer
        .write_image_data(pixels)
        .unwrap_or_else(|error| panic!("画素を書けません: {error}"));
}

fn read_png(path: &Path) -> Vec<u8> {
    let file = fs::File::open(path).unwrap_or_else(|error| panic!("開けません: {error}"));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap_or_else(|error| panic!("PNG として読めません: {error}"));
    let mut buffer = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader
        .next_frame(&mut buffer)
        .unwrap_or_else(|error| panic!("画素を読めません: {error}"));
    buffer.truncate(info.buffer_size());
    buffer
}

// 場所ごとに色と透明度が違う絵。
fn pattern() -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let alpha = if (x + y) % 7 == 0 { 160 } else { 255 };
            pixels.extend_from_slice(&[(x * 6 % 256) as u8, (y * 8 % 256) as u8, 100, alpha]);
        }
    }
    pixels
}

// 灰色の絵に、x 6〜8 の縦の赤い帯（範囲の外にある線）。
fn striped() -> Vec<u8> {
    let mut pixels = Vec::new();
    for _ in 0..HEIGHT {
        for x in 0..WIDTH {
            pixels.extend_from_slice(if (6..9).contains(&x) { &RED } else { &GRAY });
        }
    }
    pixels
}

// 絵を init して、範囲 r1（多角形と feather を指定）を足した作業フォルダ。
fn prepared(label: &str, pixels: &[u8], polygon: &str, feather: &str) -> Workdir {
    let dir = Workdir::new(label);
    write_png(&dir.file("in.png"), pixels);
    dir.ran(&["init", "--from", "in.png"]);
    dir.ran(&["region", "add", "--polygon", polygon, "--feather", feather]);
    dir
}

fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let at = (y * WIDTH + x) * 4;
    [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
}

fn stroke_args<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "stroke",
        "--points",
        "4,6 14,22 30,8 36,24",
        "--width",
        "1,7,2",
        "--color",
        "#ff000080",
        "--feather",
        "1.5",
    ];
    args.extend_from_slice(extra);
    args
}

fn smudge_args<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec![
        "smudge",
        "--points",
        "3,8 14,20 30,10 37,22",
        "--width",
        "9",
        "--strength",
        "0.8",
    ];
    args.extend_from_slice(extra);
    args
}

// region_id を除いた標準出力。範囲を付けたときと付けないときを比べるため。
fn without_region_id(mut line: Value) -> Value {
    if let Some(map) = line.as_object_mut() {
        map.remove("region_id");
    }
    line
}

fn error_code(output: &Output) -> Option<i32> {
    output.status.code()
}

#[test]
fn stroke_は濃さが全部1の範囲なら範囲を付けないときと同じ絵になる() {
    let with = prepared("stroke-whole-a", &pattern(), WHOLE, "0");
    let without = prepared("stroke-whole-b", &pattern(), WHOLE, "0");

    let a = with.ran(&stroke_args(&["--region", "r1"]));
    let b = without.ran(&stroke_args(&[]));

    assert_eq!(a["region_id"], "r1");
    assert_eq!(without_region_id(a), b);
    assert_eq!(with.pixels(), without.pixels());
    assert_ne!(with.pixels(), pattern());
}

#[test]
fn smudge_は濃さが全部1の範囲なら範囲を付けないときと同じ絵になる() {
    let with = prepared("smudge-whole-a", &pattern(), WHOLE, "0");
    let without = prepared("smudge-whole-b", &pattern(), WHOLE, "0");

    let a = with.ran(&smudge_args(&["--region", "r1"]));
    let b = without.ran(&smudge_args(&[]));

    assert_eq!(a["region_id"], "r1");
    assert_eq!(without_region_id(a), b);
    assert_eq!(with.pixels(), without.pixels());
    assert_ne!(with.pixels(), pattern());
}

#[test]
fn stroke_は範囲の外の画素を変えず範囲のぼかしの所は線が薄くなる() {
    let dir = prepared("stroke-outside", &pattern(), INNER, "2");
    let before = pattern();

    dir.ran(&[
        "stroke",
        "--points",
        "2,15 38,15",
        "--width",
        "6",
        "--color",
        "#ff0000",
        "--feather",
        "0",
        "--region",
        "r1",
    ]);

    let after = dir.pixels();
    // 範囲のぼかしの半径は ceil(3 × 2) = 6。範囲（x 10〜30）の外へ 6 画素より離れた所は、バイトまで同じ。
    for y in 0..HEIGHT {
        for x in (0..4).chain(36..WIDTH) {
            assert_eq!(pixel(&after, x, y), pixel(&before, x, y), "({x}, {y})");
        }
    }
    // 範囲の中の線は、そのままの赤。
    assert_eq!(pixel(&after, 20, 15), RED);
    // ぼかしの所（範囲の縁の外 1.5 画素）は、元とも赤とも違う中間。
    let edge = pixel(&after, 8, 15);
    assert_ne!(edge, pixel(&before, 8, 15));
    assert_ne!(edge, RED);
}

#[test]
fn smudge_は範囲の外の線をまたいでも線の色が中へ伸びない() {
    let controlled = prepared("smudge-stripe-a", &striped(), "16,4 36,4 36,26 16,26", "0");
    let free = prepared("smudge-stripe-b", &striped(), "16,4 36,4 36,26 16,26", "0");

    controlled.ran(&[
        "smudge",
        "--points",
        "2,15 34,15",
        "--width",
        "8",
        "--strength",
        "0.9",
        "--region",
        "r1",
    ]);
    free.ran(&[
        "smudge",
        "--points",
        "2,15 34,15",
        "--width",
        "8",
        "--strength",
        "0.9",
    ]);

    // 範囲なしは、赤が範囲の中へ伸びる。範囲ありは、範囲の外の赤を拾わないので、絵が 1 バイトも変わらない。
    assert!((16..36).any(|x| pixel(&free.pixels(), x, 15) != GRAY));
    assert_eq!(controlled.pixels(), striped());
}

#[test]
fn smudge_は範囲の外の画素を変えず範囲の中だけを引きのばす() {
    let dir = prepared("smudge-outside", &pattern(), INNER, "2");
    let before = pattern();

    dir.ran(&[
        "smudge",
        "--points",
        "0,15 39,15",
        "--width",
        "12",
        "--strength",
        "0.9",
        "--region",
        "r1",
    ]);

    let after = dir.pixels();
    for y in 0..HEIGHT {
        for x in (0..4).chain(36..WIDTH) {
            assert_eq!(pixel(&after, x, y), pixel(&before, x, y), "({x}, {y})");
        }
    }
    assert_ne!(after, before);
    assert!((10..30).any(|x| pixel(&after, x, 15) != pixel(&before, x, 15)));
}

#[test]
fn 線も筆も範囲に重ならなければ終了コード2で無い範囲は3で何も書かない() {
    let dir = prepared("no-overlap", &pattern(), INNER, "0");
    let before = dir.snapshot();
    // 範囲（y 5〜25）の下（y 28）にある線と筆。
    let stroke = [
        "stroke",
        "--points",
        "2,28 36,28",
        "--width",
        "2",
        "--color",
        "#ff0000",
        "--feather",
        "0",
    ];
    let smudge = [
        "smudge",
        "--points",
        "2,28 36,28",
        "--width",
        "4",
        "--strength",
        "0.5",
    ];

    for command in [stroke.to_vec(), smudge.to_vec()] {
        for dry_run in [false, true] {
            let mut apart = command.clone();
            apart.extend(["--region", "r1"]);
            let mut missing = command.clone();
            missing.extend(["--region", "r9"]);
            if dry_run {
                apart.push("--dry-run");
                missing.push("--dry-run");
            }

            let apart = dir.paint(&apart);
            let missing = dir.paint(&missing);

            assert_eq!(error_code(&apart), Some(2), "{command:?} dry_run={dry_run}");
            assert_eq!(
                error_code(&missing),
                Some(3),
                "{command:?} dry_run={dry_run}"
            );
            assert_eq!(dir.snapshot(), before);
        }
    }
}

#[test]
fn dry_run_は何も書かず本番と同じ_bbox_を出す() {
    let preview = prepared("dry-run-a", &pattern(), INNER, "2");
    let real = prepared("dry-run-b", &pattern(), INNER, "2");
    let before = preview.snapshot();

    for args in [
        stroke_args(&["--region", "r1"]),
        smudge_args(&["--region", "r1"]),
    ] {
        let mut dry = args.clone();
        dry.push("--dry-run");

        let planned = preview.ran(&dry);
        let done = real.ran(&args);

        assert_eq!(planned["dry_run"], true);
        assert_eq!(planned["bbox"], done["bbox"]);
        assert_eq!(planned["tiles"], done["tiles"]);
        assert_eq!(preview.snapshot(), before);
    }
    // bbox は、範囲のぼかしを含む四角（x 4〜36）の中に収まる。
    let bbox = &real.ran(&stroke_args(&["--region", "r1"]))["bbox"];
    assert!(bbox["x"].as_u64() >= Some(4));
    assert!(
        bbox["x"]
            .as_u64()
            .zip(bbox["w"].as_u64())
            .is_some_and(|(x, w)| x + w <= 36)
    );
}

#[test]
fn expected_revision_が違えば終了コード4で何も書かず合えば通る() {
    let dir = prepared("revision", &pattern(), INNER, "0");
    let before = dir.snapshot();

    for args in [
        stroke_args(&["--region", "r1"]),
        smudge_args(&["--region", "r1"]),
    ] {
        let mut stale = args.clone();
        stale.extend(["--expected-revision", "99"]);

        assert_eq!(error_code(&dir.paint(&stale)), Some(4), "{args:?}");
        assert_eq!(dir.snapshot(), before);
    }
    // init が 1、region add が 2 なので、今の版は 2。
    let mut fresh = stroke_args(&["--region", "r1"]);
    fresh.extend(["--expected-revision", "2"]);
    assert_eq!(dir.ran(&fresh)["project_revision"], 3);
}

fn applied(label: &str) -> Workdir {
    let dir = Workdir::new(label);
    write_png(&dir.file("in.png"), &pattern());
    dir.ran(&["init", "--from", "in.png"]);
    fs::write(dir.file("ops.ndjson"), OPS).unwrap_or_else(|error| panic!("書けません: {error}"));
    dir.ran(&["apply", "ops.ndjson"]);
    dir
}

#[test]
fn apply_の範囲つきの_stroke_と_smudge_はコマンドを順に動かしたのと同じ結果になる() {
    let together = applied("apply-a");
    let one_by_one = prepared("apply-b", &pattern(), INNER, "2");

    one_by_one.ran(&stroke_args(&["--region", "r1"]));
    one_by_one.ran(&smudge_args(&["--region", "r1"]));
    one_by_one.ran(&[
        "stroke",
        "--points",
        "2,28 36,28",
        "--width",
        "3",
        "--color",
        "#0000ff",
        "--feather",
        "0",
    ]);
    one_by_one.ran(&[
        "smudge",
        "--points",
        "3,26 37,28",
        "--width",
        "5",
        "--strength",
        "0.6",
    ]);

    assert_eq!(together.snapshot(), one_by_one.snapshot());
    assert_eq!(together.pixels(), one_by_one.pixels());
}

#[test]
fn ログは範囲を付けた行にだけ_region_を書き範囲なしの行は今までと同じ() {
    let dir = applied("log-shape");

    let lines: Vec<Value> = dir
        .log()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or(Value::Null))
        .filter(|line| line["op"] == "stroke" || line["op"] == "smudge")
        .collect();

    assert_eq!(lines.len(), 4);
    assert_eq!(
        lines
            .iter()
            .map(|line| line.get("region").cloned())
            .collect::<Vec<_>>(),
        [Some(json!("r1")), Some(json!("r1")), None, None]
    );
}

#[test]
fn 範囲つきのログを空のフォルダで再生すると元と同じになり古い形のログも再生できる() {
    let original = applied("replay-original");
    let empty = Workdir::new("replay-empty");
    fs::copy(original.file(".paint/log.ndjson"), empty.file("log.ndjson"))
        .unwrap_or_else(|error| panic!("複製できません: {error}"));
    let blobs = format!(
        "../{}/.paint/blobs",
        original.0.file_name().unwrap_or_default().to_string_lossy()
    );

    let line = empty.ran(&["apply", "log.ndjson", "--blobs", &blobs]);

    assert_eq!(line["replay"], true);
    assert_eq!(empty.snapshot(), original.snapshot());
    assert_eq!(empty.pixels(), original.pixels());

    // region の項目が無い stroke と smudge だけのログ（今までの形）も、そのまま再生できる。
    let legacy = Workdir::new("replay-legacy-original");
    let legacy_empty = Workdir::new("replay-legacy-empty");
    write_png(&legacy.file("in.png"), &pattern());
    legacy.ran(&["init", "--from", "in.png"]);
    legacy.ran(&stroke_args(&[]));
    legacy.ran(&smudge_args(&[]));
    assert!(!legacy.log().contains("\"region\""));
    fs::copy(
        legacy.file(".paint/log.ndjson"),
        legacy_empty.file("log.ndjson"),
    )
    .unwrap_or_else(|error| panic!("複製できません: {error}"));
    let legacy_blobs = format!(
        "../{}/.paint/blobs",
        legacy.0.file_name().unwrap_or_default().to_string_lossy()
    );

    legacy_empty.ran(&["apply", "log.ndjson", "--blobs", &legacy_blobs]);

    assert_eq!(legacy_empty.snapshot(), legacy.snapshot());
    assert_eq!(legacy_empty.pixels(), legacy.pixels());
}

#[test]
fn apply_の_region_が無い範囲なら終了コード3で文字でなければ行番号つきの終了コード2() {
    let dir = prepared("apply-bad", &pattern(), INNER, "0");
    let before = dir.snapshot();
    let cases = [
        (
            r##"{"op":"stroke","points":[[8,10],[32,10]],"widths":[4],"color":"#ff0000","feather":0,"region":"r9"}"##,
            3,
        ),
        (
            r##"{"op":"smudge","points":[[8,10],[32,10]],"width":4,"strength":0.5,"region":"r9"}"##,
            3,
        ),
        (
            r##"{"op":"stroke","points":[[8,10],[32,10]],"widths":[4],"color":"#ff0000","feather":0,"region":5}"##,
            2,
        ),
        (
            r##"{"op":"smudge","points":[[8,10],[32,10]],"width":4,"strength":0.5,"region":true}"##,
            2,
        ),
    ];

    for (text, code) in cases {
        fs::write(dir.file("ops.ndjson"), format!("{text}\n"))
            .unwrap_or_else(|error| panic!("書けません: {error}"));

        let output = dir.paint(&["apply", "ops.ndjson"]);

        assert_eq!(error_code(&output), Some(code), "{text}");
        assert_eq!(dir.snapshot(), before, "{text}");
    }
}

#[test]
fn view_と一緒に使うと絵の座標で書いたときと同じ絵になる() {
    // view vp-0001 は bbox 10,5,20,10・倍率 2 なので、絵の座標 = (10,5) + view の座標 ÷ 2。
    let with_view = prepared("view-a", &pattern(), INNER, "1");
    let canvas = prepared("view-b", &pattern(), INNER, "1");
    with_view.ran(&["view", "--bbox", "10,5,20,10", "--scale", "2"]);

    let a = with_view.ran(&[
        "stroke",
        "--view",
        "vp-0001",
        "--points",
        "4,4 30,12",
        "--width",
        "3",
        "--color",
        "#ff0000",
        "--feather",
        "0",
        "--region",
        "r1",
    ]);
    let b = canvas.ran(&[
        "stroke",
        "--points",
        "12,7 25,11",
        "--width",
        "3",
        "--color",
        "#ff0000",
        "--feather",
        "0",
        "--region",
        "r1",
    ]);
    let c = with_view.ran(&[
        "smudge",
        "--view",
        "vp-0001",
        "--points",
        "4,4 30,12",
        "--width",
        "4",
        "--strength",
        "0.5",
        "--region",
        "r1",
    ]);
    let d = canvas.ran(&[
        "smudge",
        "--points",
        "12,7 25,11",
        "--width",
        "4",
        "--strength",
        "0.5",
        "--region",
        "r1",
    ]);

    assert_eq!((a, c), (b, d));
    assert_eq!(with_view.pixels(), canvas.pixels());
}

#[test]
fn help_に_region_の説明と例がある() {
    let dir = Workdir::new("help");

    for command in ["stroke", "smudge"] {
        let output = dir.paint(&[command, "--help"]);
        let text = String::from_utf8_lossy(&output.stdout);

        assert_eq!(error_code(&output), Some(0));
        assert!(text.contains("--region <範囲の id>"), "{command}");
        assert!(text.contains("省くと範囲を使わ"), "{command}");
        assert!(text.contains("例 r1"), "{command}");
    }
}
