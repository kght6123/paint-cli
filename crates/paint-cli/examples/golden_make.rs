// ゴールデン画像の見本の入力（input.png）と操作列（ops.ndjson）を作る。expected.png は作らない（docs/golden-images.md の手順で、paint が書き出した絵を置く）。
// 使い方: cargo run -q -p paint-cli --example golden_make -- tests/golden
// 絵はどれも、計算で作った図形（四角・円・グラデーション・透明の縁）だけ。
use std::f64::consts::TAU;
use std::fs;
use std::path::Path;

// 見本の絵の大きさ（正方形の一辺）。小さくして、PNG を数 KB に収める。
const SIZE: u32 = 32;

// 1つの見本。input は、画素の位置（x, y）から色（R, G, B, A）を決める関数。ops は、操作列（1行が1つの操作の JSON）。
struct Case {
    name: &'static str,
    input: fn(u32, u32) -> [u8; 4],
    ops: String,
}

// 一色のべた塗り。
fn flat(_x: u32, _y: u32) -> [u8; 4] {
    [40, 90, 160, 255]
}

// 横に赤、縦に緑が増えるグラデーション。
fn gradient(x: u32, y: u32) -> [u8; 4] {
    [
        (x * 255 / (SIZE - 1)) as u8,
        (y * 255 / (SIZE - 1)) as u8,
        128,
        255,
    ]
}

// 中心が不透明で、縁に向かって透明になる丸。外は完全に透明。色は縁でも同じ（黒く混ざらないことを見る）。
fn badge(x: u32, y: u32) -> [u8; 4] {
    let (dx, dy) = (f64::from(x) + 0.5 - 16.0, f64::from(y) + 0.5 - 16.0);
    let alpha = ((14.0 - dx.hypot(dy)) * 64.0).clamp(0.0, 255.0);
    [220, 60, 60, alpha as u8]
}

// 四角の多角形（左上の x, y と右下の x, y）。
fn rect(left: f64, top: f64, right: f64, bottom: f64) -> String {
    format!("[[{left},{top}],[{right},{top}],[{right},{bottom}],[{left},{bottom}]]")
}

// 円（中心 16, 16）を 48 角形で近づけた多角形。
fn circle(radius: f64) -> String {
    let points: Vec<String> = (0..48)
        .map(|index| {
            let angle = TAU * f64::from(index) / 48.0;
            format!(
                "[{:.3},{:.3}]",
                16.0 + radius * angle.cos(),
                16.0 + radius * angle.sin()
            )
        })
        .collect();
    format!("[{}]", points.join(","))
}

// 範囲 r1 を足す操作の1行。
fn region(polygon: &str, feather: f64) -> String {
    format!(
        "{{\"op\":\"region_add\",\"region\":{{\"id\":\"r1\",\"polygon\":{polygon},\"feather\":{feather}}}}}\n"
    )
}

// r1 を色で塗る操作の1行。
fn fill(color: &str) -> String {
    format!("{{\"op\":\"fill\",\"region\":\"r1\",\"color\":\"{color}\"}}\n")
}

// 全部の見本。
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "rect_fill",
            input: flat,
            ops: region(&rect(8.0, 8.0, 24.0, 22.0), 0.0) + &fill("#ffcc00"),
        },
        Case {
            name: "circle_fill",
            input: flat,
            ops: region(&circle(10.0), 0.0) + &fill("#ffffff"),
        },
        Case {
            name: "feather_fill",
            input: gradient,
            ops: region(&rect(6.0, 6.0, 26.0, 26.0), 3.0) + &fill("#ff000080"),
        },
        Case {
            name: "feather_circle",
            input: flat,
            ops: region(&circle(9.0), 4.0) + &fill("#00e0ff"),
        },
        Case {
            name: "alpha_edge",
            input: badge,
            ops: region(&rect(0.0, 0.0, 32.0, 18.0), 2.0) + &fill("#0000ff80"),
        },
        Case {
            name: "patch_self",
            input: gradient,
            ops: region(&rect(4.0, 4.0, 16.0, 16.0), 1.0)
                + "{\"op\":\"patch_self\",\"region\":\"r1\",\"offset\":[8,0]}\n",
        },
    ]
}

// 画素の並びを PNG（RGBA、8bit）にして書く。
fn write_png(path: &Path, input: fn(u32, u32) -> [u8; 4]) -> Result<(), String> {
    let pixels: Vec<u8> = (0..SIZE)
        .flat_map(|y| (0..SIZE).flat_map(move |x| input(x, y)))
        .collect();
    let file = fs::File::create(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut encoder = png::Encoder::new(file, SIZE, SIZE);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);

    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&pixels))
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn main() -> Result<(), String> {
    let golden = std::env::args()
        .nth(1)
        .ok_or("使い方: golden_make <tests/golden のパス>")?;

    for case in cases() {
        let dir = Path::new(&golden).join(case.name);
        fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        fs::write(dir.join("ops.ndjson"), &case.ops)
            .map_err(|error| format!("{}: {error}", dir.display()))?;
        write_png(&dir.join("input.png"), case.input)?;
    }

    Ok(())
}
