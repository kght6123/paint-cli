// 本物の paint を、空の一時フォルダで動かして、終了コードと出力とファイルを確かめる（E2E）。
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

// テストで使う画像の大きさ（4×3）。
const WIDTH: u32 = 4;
const HEIGHT: u32 = 3;

// テスト用の空の一時フォルダ。paint はこのフォルダを「いまのフォルダ」として動かす。Drop で片付ける（paint-infra の test_dir.rs と同じ形）。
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

    // このフォルダで paint を動かし、終わるまで待って結果を集める。current_dir は、動かすときのいまのフォルダ。
    fn paint(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_paint"))
            .args(args)
            .current_dir(&self.path)
            .output()
            .unwrap_or_else(|error| panic!("paint を起動できません: {error}"))
    }

    // フォルダの中のファイルを JSON として読む。読めなければ、ファイル名つきでテストを落とす。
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

// 4×3 画素の見本。透明度に 255・128・1・0 を順に入れる（不透明・半透明・ほぼ透明・透明）。
// u8::try_from(x) は、u8 に入りきるときだけ Ok。unwrap_or(値) は、失敗のときの代わりの値。
fn sample_pixels() -> Vec<u8> {
    let mut pixels = Vec::new();
    // 0..n は 0 から n 未満の範囲。for は、範囲の値を順に取り出して繰り返す。
    for index in 0..(WIDTH * HEIGHT) {
        let value = u8::try_from(index * 21).unwrap_or(255);
        let alpha = [255, 128, 1, 0][usize::try_from(index % 4).unwrap_or(0)];
        // 1 画素 = 赤・緑・青・透明度の4バイトを、末尾に足す。
        pixels.extend_from_slice(&[value, 255 - value, 200, alpha]);
    }
    pixels
}

// 画素から PNG のファイルを作る。png クレートは、テストのために paint-cli の dev 依存にしている。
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

// 入力の PNG を作って、paint init --from in.png を動かす。
fn init_sample(dir: &Workdir, pixels: &[u8]) -> Output {
    write_png(&dir.file("in.png"), pixels);
    dir.paint(&["init", "--from", "in.png"])
}

// 標準エラーを JSON として読む。エラーの JSON は1行。
fn error_json(output: &Output) -> Value {
    let stderr = String::from_utf8_lossy(&output.stderr);
    serde_json::from_str(stderr.trim_end())
        .unwrap_or_else(|error| panic!("標準エラーは JSON ではありません: {error}: {stderr}"))
}

// 標準出力の JSON から、blob の名前（ハッシュ）を取り出す。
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

    // blob の中身を読む。出力の blob の名前で探す。
    let blob = fs::read(dir.file(".paint/blobs").join(blob_name(&output))).expect("blob がある");
    assert_eq!(blob, pixels);
}

#[test]
fn 透明な画素の色と半透明の画素の色は黒く変わらず_straight_のまま残る() {
    let dir = Workdir::new("init_straight");
    let mut pixels = sample_pixels();
    // 先頭の2画素を、透明（alpha 0）の白と、ほぼ透明（alpha 1）の色にする。premultiplied にすると、この色は黒に近づいて失われる。
    // pixels[..8] は先頭の8バイト。copy_from_slice は、そこへ上書きする。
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
// 2回目は別の画像を渡す。1回目の project.json が、そのまま残ることを見る。
fn すでにプロジェクトがあれば終了コード4で何も変えない() {
    let dir = Workdir::new("init_twice");
    init_sample(&dir, &sample_pixels());
    let before = fs::read(dir.file(".paint/project.json")).expect("読める");
    // iter().map(|v| ...) は、全部の値に同じ計算をする。collect() で Vec にそろえる。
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

#[test]
// フォルダの中の名前を並べて、入力の in.png と .paint だけが残っていることを見る（.paint.tmp-* が残らない）。
fn init_のあとに残るのは_paint_だけで一時フォルダは残らない() {
    let dir = Workdir::new("init_no_temp");

    init_sample(&dir, &sample_pixels());

    // read_dir はフォルダの中身を並べる。file_name() は名前、to_string_lossy は文字にする。sort() で順番をそろえる。
    let mut names: Vec<String> = fs::read_dir(&dir.path)
        .expect("読める")
        .map(|entry| {
            entry
                .expect("読める")
                .file_name()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    names.sort();
    assert_eq!(names, [".paint", "in.png"]);
}

#[test]
// set_len(n) でファイルの大きさだけを n バイトにする（中身は書かない穴あきファイルなので、ディスクはほとんど使わない）。上限は 512 MiB なので、600 MiB で断られる。
fn 大きすぎる入力は読まずに終了コード2で_paint_も作らない() {
    let dir = Workdir::new("init_too_big");
    let file = fs::File::create(dir.file("in.png")).expect("作れる");
    file.set_len(600 * 1024 * 1024).expect("伸ばせる");

    let output = dir.paint(&["init", "--from", "in.png"]);

    assert_eq!(output.status.code(), Some(2));
    let message = error_json(&output)["error"]["message"].to_string();
    assert!(message.contains("大きすぎ"), "{message}");
    assert!(!dir.file(".paint").exists());
}

// #[cfg(unix)] は、macOS や Linux のときだけ入れる印（/dev/zero は Windows に無い）。/dev/zero は読むと 0 が終わりなく出るので、通常のファイルでないと先に断られなければ終わらない。
#[cfg(unix)]
#[test]
fn 終わりの無いデバイスを入力にしても読まずに終了コード2で_paint_も作らない() {
    let dir = Workdir::new("init_dev_zero");

    let output = dir.paint(&["init", "--from", "/dev/zero"]);

    assert_eq!(output.status.code(), Some(2));
    let message = error_json(&output)["error"]["message"].to_string();
    assert!(message.contains("通常のファイル"), "{message}");
    assert!(!dir.file(".paint").exists());
}

#[test]
// 16 ビットの RGBA 1 画素。0x40FF（64.74）は 65 に、0x00FF（0.99）は 1 になる。切り捨てなら 64 と 0 になる。
fn 十六ビットの_png_は四捨五入で八ビットになって保存される() {
    let dir = Workdir::new("init_sixteen_bit");
    let file = fs::File::create(dir.file("in.png")).expect("作れる");
    let mut encoder = png::Encoder::new(file, 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Sixteen);
    let mut writer = encoder.write_header().expect("ヘッダを書ける");
    writer
        .write_image_data(&[0x40, 0xFF, 0x00, 0xFF, 0x80, 0x00, 0xFF, 0xFF])
        .expect("画素を書ける");
    drop(writer);

    let output = dir.paint(&["init", "--from", "in.png"]);

    let blob = fs::read(dir.file(".paint/blobs").join(blob_name(&output))).expect("blob がある");
    assert_eq!(blob, [0x41, 0x01, 0x80, 0xFF]);
}
