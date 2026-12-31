// filter hdr（Phase 3 の 5）を、本物の paint で確かめる。E2。
// 速さ（1,248×1,632 の絵が 5 秒以内）は、リリースビルドで測る（debug のテストには入れない）。
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const WIDTH: usize = 120;
const HEIGHT: usize = 80;
const INNER: &str = "30,20 90,20 90,60 30,60";
const OPS: &str = r#"{"op":"region_add","region":{"polygon":[[30,20],[90,20],[90,60],[30,60]],"feather":2}}
{"op":"filter","name":"hdr","strength":35,"region":"r1"}
{"op":"filter","name":"hdr","strength":20,"all":true}
"#;

struct Workdir(PathBuf);

impl Workdir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("paint-hdr-{label}-{}", std::process::id()));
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

    fn code(&self, args: &[&str]) -> Option<i32> {
        self.paint(args).status.code()
    }

    fn pixels(&self) -> Vec<u8> {
        self.ran(&["export", "out.png"]);
        read_png(&self.file("out.png"))
    }

    fn log(&self) -> String {
        fs::read_to_string(self.file(".paint/log.ndjson"))
            .unwrap_or_else(|error| panic!("ログを読めません: {error}"))
    }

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
                    let name = entry
                        .path()
                        .strip_prefix(&self.0)
                        .unwrap_or(&entry.path())
                        .display()
                        .to_string();
                    entries.push((name, fs::read(entry.path()).unwrap_or_default()));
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

fn write_png(path: &Path, pixels: &[u8], width: usize, height: usize) {
    let file = fs::File::create(path).unwrap_or_else(|error| panic!("作れません: {error}"));
    let mut encoder = png::Encoder::new(file, width as u32, height as u32);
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

// 色も明るさも透明度もいろいろな絵（透明度 0 の画素もある）。
fn scene(width: usize, height: usize) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let alpha = if (x / 7 + y / 5) % 6 == 0 { 0 } else { 255 };
            pixels.extend_from_slice(&[
                ((x * 5 + y * 2) % 256) as u8,
                ((x * 3 + y * 7 + 40) % 256) as u8,
                ((x * x / 9 + y) % 256) as u8,
                alpha,
            ]);
        }
    }
    pixels
}

fn transposed(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len());
    for x in 0..width {
        for y in 0..height {
            let at = (y * width + x) * 4;
            out.extend_from_slice(&pixels[at..at + 4]);
        }
    }
    out
}

fn prepared(label: &str, pixels: &[u8], width: usize, height: usize) -> Workdir {
    let dir = Workdir::new(label);
    write_png(&dir.file("in.png"), pixels, width, height);
    dir.ran(&["init", "--from", "in.png"]);
    dir
}

fn with_region(label: &str, polygon: &str, feather: &str) -> Workdir {
    let dir = prepared(label, &scene(WIDTH, HEIGHT), WIDTH, HEIGHT);
    dir.ran(&["region", "add", "--polygon", polygon, "--feather", feather]);
    dir
}

fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let at = (y * WIDTH + x) * 4;
    [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
}

// OKLab の L。
fn lightness(rgb: [u8; 3]) -> f64 {
    let linear = rgb.map(|value| {
        let encoded = f64::from(value) / 255.0;
        if encoded <= 0.04045 {
            encoded / 12.92
        } else {
            ((encoded + 0.055) / 1.055).powf(2.4)
        }
    });
    let lms = [
        0.412_221_470_8 * linear[0] + 0.536_332_536_3 * linear[1] + 0.051_445_992_9 * linear[2],
        0.211_903_498_2 * linear[0] + 0.680_699_545_1 * linear[1] + 0.107_396_956_6 * linear[2],
        0.088_302_461_9 * linear[0] + 0.281_718_837_6 * linear[1] + 0.629_978_700_5 * linear[2],
    ]
    .map(f64::cbrt);

    0.210_454_255_3 * lms[0] + 0.793_617_785_0 * lms[1] - 0.004_072_046_8 * lms[2]
}

// 上 40% が patch の色、下 60% が白に近い絵（96×64）。patch は明るさの順位が低く、手本に移すと暗くなる側になる。
fn patch_over_white(patch: [u8; 3]) -> Vec<u8> {
    (0..96 * 64)
        .flat_map(|i| {
            let color = if i / 96 < 26 { patch } else { [250, 250, 250] };
            [color[0], color[1], color[2], 255]
        })
        .collect()
}

fn patch_change(patch: [u8; 3], strength: &str) -> (f64, f64) {
    let label = format!("patch-{}-{}-{}-{strength}", patch[0], patch[1], patch[2]);
    let dir = prepared(&label, &patch_over_white(patch), 96, 64);

    dir.ran(&["filter", "hdr", "--strength", strength, "--all"]);

    let after = dir.pixels();
    let at = (10 * 96 + 40) * 4;

    (
        lightness(patch),
        lightness([after[at], after[at + 1], after[at + 2]]),
    )
}

#[test]
fn 強さを上げるほど元から離れる() {
    let original = scene(WIDTH, HEIGHT);
    let distance = |strength: &str| {
        let dir = prepared(&format!("strength-{strength}"), &original, WIDTH, HEIGHT);
        dir.ran(&["filter", "hdr", "--strength", strength, "--all"]);
        let after = dir.pixels();

        original
            .iter()
            .zip(&after)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum::<u64>()
    };

    let [weak, middle, strong] = ["10", "50", "100"].map(distance);

    assert!(
        0 < weak && weak < middle && middle < strong,
        "{weak} {middle} {strong}"
    );
}

#[test]
fn 肌の守りの真ん中の色の見本は暗くならない() {
    // 色相 50 度で、L 0.85 以上、彩度 0.03〜0.06 の、sRGB に入る見本（L 0.85・0.9・0.9・0.95 と、彩度 0.03・0.045・0.06・0.03）。
    for patch in [
        [223, 201, 189],
        [248, 214, 196],
        [255, 211, 187],
        [255, 233, 221],
    ] {
        for strength in ["30", "100"] {
            let (before, after) = patch_change(patch, strength);

            assert!(
                after >= before - 0.002,
                "{patch:?} 強さ {strength}: L {before} → {after}"
            );
        }
    }
}

#[test]
fn 肌の色でなければ同じ明るさの見本が暗くなる() {
    // 色相 230 度の青みがかった見本（L 0.9、彩度 0.045）。
    let (before, after) = patch_change([196, 217, 244], "100");

    assert!(after < before - 0.03, "L {before} → {after}");
}

#[test]
fn 縦横を入れ替えた絵は入れ替えた結果と同じ絵になる() {
    let (width, height) = (210, 130);
    let original = scene(width, height);
    let swapped = transposed(&original, width, height);
    let straight = prepared("swap-a", &original, width, height);
    let turned = prepared("swap-b", &swapped, height, width);

    straight.ran(&["filter", "hdr", "--strength", "70", "--all"]);
    turned.ran(&["filter", "hdr", "--strength", "70", "--all"]);

    assert_eq!(
        transposed(&turned.pixels(), height, width),
        straight.pixels()
    );
}

#[test]
fn 縦横を入れ替えた絵の範囲つきも入れ替えた結果と同じ絵になる() {
    let (width, height) = (150, 100);
    let original = scene(width, height);
    let swapped = transposed(&original, width, height);
    let straight = prepared("swap-region-a", &original, width, height);
    let turned = prepared("swap-region-b", &swapped, height, width);
    straight.ran(&[
        "region",
        "add",
        "--polygon",
        "20,10 90,10 90,70 20,70",
        "--feather",
        "0",
    ]);
    turned.ran(&[
        "region",
        "add",
        "--polygon",
        "10,20 70,20 70,90 10,90",
        "--feather",
        "0",
    ]);

    straight.ran(&["filter", "hdr", "--strength", "55", "--region", "r1"]);
    turned.ran(&["filter", "hdr", "--strength", "55", "--region", "r1"]);

    assert_eq!(
        transposed(&turned.pixels(), height, width),
        straight.pixels()
    );
}

#[test]
fn 範囲を付けると範囲の外は元のバイトのままで透明度は変わらない() {
    let dir = with_region("outside", INNER, "2");
    let before = dir.pixels();

    let line = dir.ran(&["filter", "hdr", "--strength", "100", "--region", "r1"]);

    let after = dir.pixels();
    let mut changed_inside = 0;
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let (b, a) = (pixel(&before, x, y), pixel(&after, x, y));
            assert_eq!(a[3], b[3], "透明度 ({x}, {y})");
            // 範囲（x 30〜90、y 20〜60）にぼかし（2）の 3 倍の 6 を足した四角の外。
            if !(24..96).contains(&x) || !(14..66).contains(&y) || b[3] == 0 {
                assert_eq!(a, b, "({x}, {y})");
            } else if a != b {
                changed_inside += 1;
            }
        }
    }
    assert!(changed_inside > 1000, "{changed_inside}");
    assert_eq!(line["region_id"], "r1");
    assert_eq!(line["bbox"], json!({"x": 24, "y": 14, "w": 72, "h": 52}));
}

#[test]
fn 範囲を付けても計算は絵の全体で行い範囲の中は全体にかけたときと同じになる() {
    let part = with_region("whole-calc-a", INNER, "0");
    let whole = prepared("whole-calc-b", &scene(WIDTH, HEIGHT), WIDTH, HEIGHT);

    part.ran(&["filter", "hdr", "--strength", "80", "--region", "r1"]);
    whole.ran(&["filter", "hdr", "--strength", "80", "--all"]);

    let (a, b) = (part.pixels(), whole.pixels());
    for (x, y) in [(30, 20), (60, 40), (89, 59), (45, 33)] {
        assert_eq!(pixel(&a, x, y), pixel(&b, x, y), "({x}, {y})");
    }
}

#[test]
fn 透明度0の画素は元のバイトのまま() {
    let dir = prepared("transparent", &scene(WIDTH, HEIGHT), WIDTH, HEIGHT);
    let before = dir.pixels();

    dir.ran(&["filter", "hdr", "--strength", "100", "--all"]);

    let after = dir.pixels();
    let hidden: Vec<_> = before
        .chunks(4)
        .zip(after.chunks(4))
        .filter(|(b, _)| b[3] == 0)
        .collect();
    assert!(hidden.len() > 100);
    assert!(hidden.iter().all(|(b, a)| a == b));
}

#[test]
fn dry_run_は何も書かず本番と同じ_bbox_を出す() {
    let preview = with_region("dry-a", INNER, "2");
    let real = with_region("dry-b", INNER, "2");
    let before = preview.snapshot();

    for scope in [["--region", "r1"], ["--all", ""]] {
        let mut args = vec!["filter", "hdr", "--strength", "40", scope[0]];
        if !scope[1].is_empty() {
            args.push(scope[1]);
        }
        let mut dry = args.clone();
        dry.push("--dry-run");

        let planned = preview.ran(&dry);
        let done = real.ran(&args);

        assert_eq!(planned["command"], "filter");
        assert_eq!(planned["dry_run"], true);
        assert_eq!(planned["bbox"], done["bbox"]);
        assert_eq!(planned["tiles"], done["tiles"]);
        assert_eq!(preview.snapshot(), before);
    }
    let all = real.ran(&["filter", "hdr", "--strength", "40", "--all"]);
    assert_eq!(
        all["bbox"],
        json!({"x": 0, "y": 0, "w": WIDTH, "h": HEIGHT})
    );
    assert_eq!(all["all"], true);
    assert_eq!(all["name"], "hdr");
    assert_eq!(all["strength"], 40);
}

#[test]
fn 強さが1から100の整数でなければ終了コード2で何も書かない() {
    let dir = with_region("bad-strength", INNER, "0");
    let before = dir.snapshot();

    for strength in ["0", "101", "-5", "3.5", "abc", "", "1e2"] {
        let args = ["filter", "hdr", "--strength", strength, "--all"];

        assert_eq!(dir.code(&args), Some(2), "{strength:?}");
    }
    assert_eq!(dir.code(&["filter", "hdr", "--all"]), Some(2));
    assert_eq!(dir.snapshot(), before);
}

#[test]
fn region_と_all_は両方もどちらも無しも終了コード2で無い範囲は3で版が違えば4() {
    let dir = with_region("scope", INNER, "0");
    let before = dir.snapshot();

    assert_eq!(
        dir.code(&[
            "filter",
            "hdr",
            "--strength",
            "50",
            "--region",
            "r1",
            "--all"
        ]),
        Some(2)
    );
    assert_eq!(dir.code(&["filter", "hdr", "--strength", "50"]), Some(2));
    assert_eq!(
        dir.code(&["filter", "hdr", "--strength", "50", "--region", "r9"]),
        Some(3)
    );
    assert_eq!(
        dir.code(&[
            "filter",
            "hdr",
            "--strength",
            "50",
            "--all",
            "--expected-revision",
            "99"
        ]),
        Some(4)
    );
    assert_eq!(dir.snapshot(), before);
    let line = dir.ran(&[
        "filter",
        "hdr",
        "--strength",
        "50",
        "--all",
        "--expected-revision",
        "2",
    ]);
    assert_eq!(line["project_revision"], 3);
}

#[test]
fn ログの行は仕上げの名前と強さを持ち範囲なら_region_で全体なら_all_を書く() {
    let dir = with_region("log", INNER, "1");

    dir.ran(&["filter", "hdr", "--strength", "35", "--region", "r1"]);
    dir.ran(&["filter", "hdr", "--strength", "20", "--all"]);

    let lines: Vec<Value> = dir
        .log()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or(Value::Null))
        .filter(|line| line["op"] == "filter")
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(
        (
            &lines[0]["name"],
            &lines[0]["strength"],
            &lines[0]["region"],
            &lines[0]["all"]
        ),
        (&json!("hdr"), &json!(35), &json!("r1"), &Value::Null)
    );
    assert_eq!(
        (&lines[1]["strength"], &lines[1]["region"], &lines[1]["all"]),
        (&json!(20), &Value::Null, &json!(true))
    );
}

fn applied(label: &str) -> Workdir {
    let dir = prepared(label, &scene(WIDTH, HEIGHT), WIDTH, HEIGHT);
    fs::write(dir.file("ops.ndjson"), OPS).unwrap_or_else(|error| panic!("書けません: {error}"));
    dir.ran(&["apply", "ops.ndjson"]);
    dir
}

#[test]
fn apply_の_filter_はコマンドを順に動かしたのと同じ結果になる() {
    let together = applied("apply-a");
    let one_by_one = with_region("apply-b", INNER, "2");

    one_by_one.ran(&["filter", "hdr", "--strength", "35", "--region", "r1"]);
    one_by_one.ran(&["filter", "hdr", "--strength", "20", "--all"]);

    assert_eq!(together.snapshot(), one_by_one.snapshot());
    assert_eq!(together.pixels(), one_by_one.pixels());
}

#[test]
fn ログを空のフォルダで再生すると元と同じ絵になる() {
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
}

#[test]
fn apply_の_filter_の誤りは終了コードを返し何も書かない() {
    let dir = with_region("apply-bad", INNER, "0");
    let before = dir.snapshot();
    let cases = [
        (
            r#"{"op":"filter","name":"hdr","strength":40,"region":"r9"}"#,
            3,
        ),
        (r#"{"op":"filter","name":"hdr","strength":0,"all":true}"#, 2),
        (
            r#"{"op":"filter","name":"hdr","strength":101,"all":true}"#,
            2,
        ),
        (r#"{"op":"filter","name":"hdr","strength":40}"#, 2),
        (
            r#"{"op":"filter","name":"hdr","strength":40,"region":"r1","all":true}"#,
            2,
        ),
        (
            r#"{"op":"filter","name":"sepia","strength":40,"all":true}"#,
            2,
        ),
    ];

    for (text, code) in cases {
        fs::write(dir.file("ops.ndjson"), format!("{text}\n"))
            .unwrap_or_else(|error| panic!("書けません: {error}"));

        assert_eq!(dir.code(&["apply", "ops.ndjson"]), Some(code), "{text}");
        assert_eq!(dir.snapshot(), before, "{text}");
    }
}

#[test]
fn help_に_strength_と_region_と_all_の説明と例がある() {
    let dir = Workdir::new("help");

    let output = dir.paint(&["filter", "hdr", "--help"]);
    let text = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(0));
    for needle in [
        "--strength <1〜100>",
        "1〜100 の整数",
        "例 60",
        "--region <範囲の id>",
        "例 r1",
        "--all",
        "どちらか 1 つを必ず書く",
        "paint filter hdr --strength 60 --all",
    ] {
        assert!(text.contains(needle), "{needle}");
    }
}
