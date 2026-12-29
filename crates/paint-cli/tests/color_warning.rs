// sRGB と確認できない入力画像を読んだときの警告（DESIGN §4）を、本物の paint で確かめる。警告は標準エラーに JSON 1 行で出し、終了コードと標準出力は変えない。
// 画像は、このテストが作った図形だけ（1 色の四角）。
use serde_json::Value;
use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

// 空の一時フォルダ。Drop で片付ける。
struct Workdir(PathBuf);

impl Workdir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("paint-color-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap_or_else(|error| panic!("作れません: {error}"));
        Self(path)
    }

    fn paint(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_paint"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap_or_else(|error| panic!("paint を起動できません: {error}"))
    }
}

impl Drop for Workdir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Display P3 の原色だけを持つ ICC プロファイル（128 バイトの見出し＋タグの表＋XYZ 3 つ。原色は公開されている規格の値）。
fn display_p3_profile() -> Vec<u8> {
    let rows = [
        [0.5151, 0.2412, -0.0011],
        [0.2920, 0.6922, 0.0419],
        [0.1571, 0.0666, 0.7841],
    ];
    let mut profile = vec![0; 128];
    profile[16..20].copy_from_slice(b"RGB ");
    profile.extend(3u32.to_be_bytes());
    for (index, name) in [b"rXYZ", b"gXYZ", b"bXYZ"].iter().enumerate() {
        profile.extend(name.iter());
        profile.extend((128 + 4 + 36 + index as u32 * 20).to_be_bytes());
        profile.extend(20u32.to_be_bytes());
    }
    for row in rows {
        profile.extend(b"XYZ \0\0\0\0");
        for value in row {
            profile.extend(((value * 65536.0_f64).round() as i32).to_be_bytes());
        }
    }
    profile
}

// 2×2 の赤い四角の PNG。profile があれば ICC として、srgb が true なら sRGB の印を付けて書く。
fn write_png(path: &Path, profile: Option<Vec<u8>>, srgb: bool) {
    let mut info = png::Info::with_size(2, 2);
    info.color_type = png::ColorType::Rgba;
    info.bit_depth = png::BitDepth::Eight;
    info.icc_profile = profile.map(Cow::Owned);
    let file = fs::File::create(path).unwrap_or_else(|error| panic!("作れません: {error}"));
    let mut encoder = png::Encoder::with_info(file, info).unwrap_or_else(|error| panic!("{error}"));
    if srgb {
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    }
    let mut writer = encoder
        .write_header()
        .unwrap_or_else(|error| panic!("{error}"));
    writer
        .write_image_data(&[255, 0, 0, 255].repeat(4))
        .unwrap_or_else(|error| panic!("{error}"));
}

// 標準エラーの 1 行目を JSON として読む。
fn stderr_json(output: &Output) -> Value {
    let text = String::from_utf8_lossy(&output.stderr);
    serde_json::from_str(text.trim())
        .unwrap_or_else(|error| panic!("JSON ではありません: {error}: {text}"))
}

#[test]
fn init_は_srgb_と確認できない入力に警告を標準エラーに出し_終了コードと標準出力は変えない() {
    let dir = Workdir::new("init-p3");
    write_png(&dir.0.join("in.png"), Some(display_p3_profile()), false);

    let output = dir.paint(&["init", "--from", "in.png"]);

    assert_eq!(output.status.code(), Some(0));
    let warning = stderr_json(&output);
    assert_eq!(warning["warning"]["kind"], "non_srgb");
    assert!(
        warning["warning"]["message"]
            .as_str()
            .is_some_and(|text| text.contains("原色"))
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.lines().count(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(stdout.trim())
            .map(|line| line["command"].clone())
            .ok(),
        Some(Value::from("init"))
    );
    assert!(dir.0.join(".paint").is_dir());
}

#[test]
fn init_は_srgb_の印のある画像と何も書かれていない画像には警告を出さない() {
    for (label, srgb) in [("srgb", true), ("plain", false)] {
        let dir = Workdir::new(label);
        write_png(&dir.0.join("in.png"), None, srgb);

        let output = dir.paint(&["init", "--from", "in.png"]);

        assert_eq!(output.status.code(), Some(0), "{label}");
        assert!(
            output.stderr.is_empty(),
            "{label}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn init_は読めない入力には警告を出さず_エラーだけを出す() {
    let dir = Workdir::new("init-bad");
    fs::write(dir.0.join("in.png"), b"GIF89a not an image")
        .unwrap_or_else(|error| panic!("{error}"));

    let output = dir.paint(&["init", "--from", "in.png"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr_json(&output).get("warning").is_none());
}

#[test]
fn patch_の外部_png_も_srgb_と確認できなければ警告し_終了コードは変えない() {
    let dir = Workdir::new("patch-p3");
    write_png(&dir.0.join("in.png"), None, true);
    write_png(&dir.0.join("ext.png"), Some(display_p3_profile()), false);
    assert_eq!(
        dir.paint(&["init", "--from", "in.png"]).status.code(),
        Some(0)
    );
    let region = [
        "region",
        "add",
        "--polygon",
        "0,0 2,0 2,2 0,2",
        "--feather",
        "0",
    ];
    assert_eq!(dir.paint(&region).status.code(), Some(0));

    let output = dir.paint(&[
        "patch",
        "--region",
        "r1",
        "--from",
        "external",
        "--path",
        "ext.png",
        "--place",
        "0,0,2,2",
        "--dry-run",
    ]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stderr_json(&output)["warning"]["kind"], "non_srgb");
}
