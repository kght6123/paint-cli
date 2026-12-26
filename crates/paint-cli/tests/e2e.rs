use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const WIDTH: u32 = 4;
const HEIGHT: u32 = 3;

struct Workdir {
    path: PathBuf,
}

impl Workdir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("paint-e2e-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap_or_else(|error| panic!("作れません: {error}"));
        Self { path }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    fn paint(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_paint"))
            .args(args)
            .current_dir(&self.path)
            .output()
            .unwrap_or_else(|error| panic!("paint を起動できません: {error}"))
    }

    fn read_json(&self, name: &str) -> Value {
        let text = fs::read_to_string(self.file(name))
            .unwrap_or_else(|error| panic!("{name} を読めません: {error}"));
        serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("{name} は JSON ではありません: {error}"))
    }
}

impl Drop for Workdir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn sample_pixels() -> Vec<u8> {
    let mut pixels = Vec::new();
    for index in 0..(WIDTH * HEIGHT) {
        let value = u8::try_from(index * 21).unwrap_or(255);
        let alpha = [255, 128, 1, 0][usize::try_from(index % 4).unwrap_or(0)];
        pixels.extend_from_slice(&[value, 255 - value, 200, alpha]);
    }
    pixels
}

fn write_png(path: &Path, pixels: &[u8]) {
    let file = fs::File::create(path).unwrap_or_else(|error| panic!("作れません: {error}"));
    let mut encoder = png::Encoder::new(file, WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .unwrap_or_else(|error| panic!("ヘッダを書けません: {error}"));
    writer
        .write_image_data(pixels)
        .unwrap_or_else(|error| panic!("画素を書けません: {error}"));
}

fn init_sample(dir: &Workdir, pixels: &[u8]) -> Output {
    write_png(&dir.file("in.png"), pixels);
    dir.paint(&["init", "--from", "in.png"])
}

fn error_json(output: &Output) -> Value {
    let stderr = String::from_utf8_lossy(&output.stderr);
    serde_json::from_str(stderr.trim_end())
        .unwrap_or_else(|error| panic!("標準エラーは JSON ではありません: {error}: {stderr}"))
}

fn blob_name(output: &Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value: Value = serde_json::from_str(stdout.trim_end())
        .unwrap_or_else(|error| panic!("標準出力は JSON ではありません: {error}: {stdout}"));
    value["blob"].as_str().unwrap_or_default().to_string()
}

#[test]
fn init_は終了コード0で結果を標準出力に1行だけ出す() {
    let dir = Workdir::new("init_stdout");

    let output = init_sample(&dir, &sample_pixels());

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.lines().count(), 1);
    let value: Value = serde_json::from_str(stdout.trim_end()).expect("標準出力は JSON");
    assert_eq!(value["command"], "init");
    assert_eq!(
        (value["width"].clone(), value["height"].clone()),
        (4.into(), 3.into())
    );
}

#[test]
fn init_の_blob_は入力の画素と透明度まで完全に一致する() {
    let dir = Workdir::new("init_blob");
    let pixels = sample_pixels();

    let output = init_sample(&dir, &pixels);

    let blob = fs::read(dir.file(".paint/blobs").join(blob_name(&output))).expect("blob がある");
    assert_eq!(blob, pixels);
}

#[test]
fn 透明な画素の色と半透明の画素の色は黒く変わらず_straight_のまま残る() {
    let dir = Workdir::new("init_straight");
    let mut pixels = sample_pixels();
    pixels[..8].copy_from_slice(&[255, 255, 255, 0, 250, 240, 230, 1]);

    let output = init_sample(&dir, &pixels);

    let blob = fs::read(dir.file(".paint/blobs").join(blob_name(&output))).expect("blob がある");
    assert_eq!(&blob[..8], &[255, 255, 255, 0, 250, 240, 230, 1]);
}

#[test]
fn init_のプロジェクトは通し番号1と画像の参照を持つ() {
    let dir = Workdir::new("init_project");

    let output = init_sample(&dir, &sample_pixels());

    let project = dir.read_json(".paint/project.json");
    assert_eq!(project["last_seq"], 1);
    assert_eq!(project["project_revision"], 1);
    assert_eq!(project["image"]["blob"], blob_name(&output));
    assert_eq!(project["image"]["width"], 4);
    assert_eq!(project["image"]["height"], 3);
}

#[test]
fn init_のログは先頭にヘッダを持ち次の行が通し番号1() {
    let dir = Workdir::new("init_log");

    let output = init_sample(&dir, &sample_pixels());

    let text = fs::read_to_string(dir.file(".paint/log.ndjson")).expect("ログがある");
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("1行ずつ JSON"))
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["type"], "header");
    assert_eq!(lines[0]["format"], 1);
    assert_eq!(lines[0]["app_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(lines[0]["input_blake3"], blob_name(&output));
    assert_eq!(lines[1]["seq"], 1);
    assert_eq!(lines[1]["op"], "init");
}

#[test]
fn すでにプロジェクトがあれば終了コード4で何も変えない() {
    let dir = Workdir::new("init_twice");
    init_sample(&dir, &sample_pixels());
    let before = fs::read(dir.file(".paint/project.json")).expect("読める");
    let other: Vec<u8> = sample_pixels().iter().map(|v| 255 - v).collect();

    let output = init_sample(&dir, &other);

    assert_eq!(output.status.code(), Some(4));
    assert!(output.stdout.is_empty());
    assert_eq!(error_json(&output)["error"]["kind"], "conflict");
    assert_eq!(
        fs::read(dir.file(".paint/project.json")).expect("読める"),
        before
    );
}

#[test]
fn 入力のファイルが無ければ終了コード3で_paint_も作らない() {
    let dir = Workdir::new("init_missing");

    let output = dir.paint(&["init", "--from", "none.png"]);

    assert_eq!(output.status.code(), Some(3));
    assert_eq!(error_json(&output)["error"]["kind"], "not_found");
    assert!(!dir.file(".paint").exists());
}

#[test]
fn png_として読めない入力は終了コード2で_paint_も作らない() {
    let dir = Workdir::new("init_not_png");
    fs::write(dir.file("in.png"), b"not a png").expect("書ける");

    let output = dir.paint(&["init", "--from", "in.png"]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(error_json(&output)["error"]["kind"], "invalid_input");
    assert!(!dir.file(".paint").exists());
}

#[test]
fn from_を付けない_init_は引数エラーで終了コード2() {
    let dir = Workdir::new("init_no_from");

    let output = dir.paint(&["init"]);

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(error_json(&output)["error"]["kind"], "usage");
}
