// ゴールデン画像（見本の絵）との比較（ハーネス設計 §4・§8）。
// tests/golden/<名前>/ に、input.png（入力）・ops.ndjson（操作列）・expected.png（見本）を置く。
// 本物の paint で init → apply → export を動かし、書き出した絵を見本と、画素ごと・チャンネル（R・G・B・A）ごとに比べる。
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

// 見本との違いを許す幅。設計書 §4 のリプレイ合格基準「各ch ±1 以内」。
const TOLERANCE: u8 = 1;

// チャンネルの名前。画素は R・G・B・A の順に4バイト。
const CHANNELS: [char; 4] = ['R', 'G', 'B', 'A'];

// 1つの見本のフォルダの中のファイル名。
const EXPECTED_FILE: &str = "expected.png";
const INPUT_FILE: &str = "input.png";
const OPS_FILE: &str = "ops.ndjson";

// 画素を並べた絵。pixels は1画素4バイトの RGBA（straight alpha、8bit）。
struct Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

// 見つけた食い違い。
#[derive(Debug, PartialEq)]
enum Problem {
    // 見本はあるが、出力が出ない（操作列 ops.ndjson が無い）。
    OnlyExpected(String),
    // 出力は出るが、見本 expected.png が無い。
    OnlyActual(String),
    // 絵の大きさが違う。
    SizeDiffers {
        name: String,
        expected: (u32, u32),
        actual: (u32, u32),
    },
    // 許す幅を超えた違いがある。count は幅を超えたチャンネルの数、max は最大の差、first は最初の場所（x, y, チャンネル）。
    PixelsDiffer {
        name: String,
        count: usize,
        max: u8,
        first: (u32, u32, char),
    },
}

// テスト用の一時フォルダ。Drop で片付ける。
struct TempDir {
    path: PathBuf,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Problem::OnlyExpected(name) => {
                write!(
                    f,
                    "{name}: 見本だけあります（操作列 {OPS_FILE} がありません）"
                )
            }
            Problem::OnlyActual(name) => {
                write!(
                    f,
                    "{name}: 出力だけあります（見本 {EXPECTED_FILE} がありません）"
                )
            }
            Problem::SizeDiffers {
                name,
                expected,
                actual,
            } => write!(
                f,
                "{name}: 大きさが違います（見本 {}×{}、出力 {}×{}）",
                expected.0, expected.1, actual.0, actual.1
            ),
            Problem::PixelsDiffer {
                name,
                count,
                max,
                first,
            } => write!(
                f,
                "{name}: ±{TOLERANCE} を超える違いが {count} チャンネルあります（最大 {max}、最初は x={} y={} の {}）",
                first.0, first.1, first.2
            ),
        }
    }
}

impl TempDir {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("paint-golden-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap_or_else(|error| panic!("作れません: {error}"));
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

// 2枚の絵を比べる。大きさが違う、または1チャンネルでも幅を超えて違えば、その食い違いを返す。
fn compare_images(name: &str, expected: &Image, actual: &Image) -> Option<Problem> {
    let same_size = (expected.width, expected.height) == (actual.width, actual.height);
    let mut count = 0;
    let mut max = 0;
    let mut first = None;

    if !same_size {
        return Some(Problem::SizeDiffers {
            name: name.to_string(),
            expected: (expected.width, expected.height),
            actual: (actual.width, actual.height),
        });
    }
    for (index, (want, got)) in expected.pixels.iter().zip(&actual.pixels).enumerate() {
        let diff = want.abs_diff(*got);
        if diff > TOLERANCE {
            count += 1;
            max = max.max(diff);
            first = first.or(Some(index));
        }
    }

    first.map(|index| {
        let pixel = u32::try_from(index / 4).unwrap_or(u32::MAX);
        Problem::PixelsDiffer {
            name: name.to_string(),
            count,
            max,
            first: (
                pixel % expected.width,
                pixel / expected.width,
                CHANNELS[index % 4],
            ),
        }
    })
}

// 見本の一式と出力の一式を、名前で突き合わせる。どちらかだけにある名前と、絵の違いを、名前順に返す。
fn compare_sets(
    expected: &BTreeMap<String, Image>,
    actual: &BTreeMap<String, Image>,
) -> Vec<Problem> {
    let names: BTreeSet<&String> = expected.keys().chain(actual.keys()).collect();

    names
        .into_iter()
        .filter_map(|name| match (expected.get(name), actual.get(name)) {
            (Some(want), Some(got)) => compare_images(name, want, got),
            (Some(_), None) => Some(Problem::OnlyExpected(name.clone())),
            (None, Some(_)) => Some(Problem::OnlyActual(name.clone())),
            (None, None) => None,
        })
        .collect()
}

// PNG を読む。RGBA の 8bit でなければ断る（見本も出力も paint が書く形）。
fn read_png(path: &Path) -> Result<Image, String> {
    let file = fs::File::open(path)
        .map_err(|error| format!("{} を開けません: {error}", path.display()))?;
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .map_err(|error| format!("{} を PNG として読めません: {error}", path.display()))?;
    let mut buffer = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("大きさを数えられません")?
    ];
    let info = reader
        .next_frame(&mut buffer)
        .map_err(|error| format!("{} の画素を読めません: {error}", path.display()))?;

    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err(format!("{} は RGBA の 8bit ではありません", path.display()));
    }
    buffer.truncate(info.buffer_size());

    Ok(Image {
        width: info.width,
        height: info.height,
        pixels: buffer,
    })
}

// dir の直下のフォルダの名前を、名前順に返す。dir が無ければ空（見本が0個）。
fn case_names(dir: &Path) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    if !dir.is_dir() {
        return Ok(names);
    }
    for entry in
        fs::read_dir(dir).map_err(|error| format!("{} を読めません: {error}", dir.display()))?
    {
        let entry = entry.map_err(|error| format!("{} を読めません: {error}", dir.display()))?;
        if entry.path().is_dir() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    Ok(names)
}

// paint を case_dir（作業用のフォルダ）で動かす。失敗したら、標準エラーつきで Err。
fn run_paint(work: &Path, args: &[&Path]) -> Result<(), String> {
    let output = Command::new(env!("CARGO_BIN_EXE_paint"))
        .args(args)
        .current_dir(work)
        .output()
        .map_err(|error| format!("paint を起動できません: {error}"))?;

    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "paint {args:?} が失敗しました: {}",
        String::from_utf8_lossy(&output.stderr)
    ))
}

// 1つの見本の操作列を、空の作業フォルダで動かして、書き出した絵を返す。
fn run_case(case: &Path, work: &Path) -> Result<Image, String> {
    fs::create_dir_all(work)
        .map_err(|error| format!("{} を作れません: {error}", work.display()))?;
    let input = case.join(INPUT_FILE);
    let ops = case.join(OPS_FILE);
    let out = Path::new("out.png");

    run_paint(work, &[Path::new("init"), Path::new("--from"), &input])?;
    run_paint(work, &[Path::new("apply"), &ops])?;
    run_paint(work, &[Path::new("export"), out])?;

    read_png(&work.join(out))
}

// golden の下の見本を全部、操作列から作り直して見本と比べる。見本が0個なら、食い違いは無し。
fn check_golden(golden: &Path, work: &Path) -> Result<Vec<Problem>, String> {
    let mut expected = BTreeMap::new();
    let mut actual = BTreeMap::new();

    for name in case_names(golden)? {
        let case = golden.join(&name);
        if case.join(EXPECTED_FILE).is_file() {
            expected.insert(name.clone(), read_png(&case.join(EXPECTED_FILE))?);
        }
        if case.join(OPS_FILE).is_file() {
            actual.insert(name.clone(), run_case(&case, &work.join(&name))?);
        }
    }

    Ok(compare_sets(&expected, &actual))
}

// 食い違いを1行ずつの文にする。
fn describe(problems: &[Problem]) -> String {
    problems
        .iter()
        .map(Problem::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

// 全チャンネルが同じ値の絵（比べるテスト用）。
fn flat(width: u32, height: u32, rgba: [u8; 4]) -> Image {
    Image {
        width,
        height,
        pixels: rgba.repeat(usize::try_from(width * height).unwrap_or(0)),
    }
}

// 1チャンネルだけ差をつけた絵。channel は 0〜3（R・G・B・A）、delta は足す量。
fn nudged(image: &Image, pixel: usize, channel: usize, delta: i16) -> Image {
    let mut pixels = image.pixels.clone();
    let index = pixel * 4 + channel;
    pixels[index] = u8::try_from(i16::from(pixels[index]) + delta).unwrap_or(u8::MAX);
    Image {
        width: image.width,
        height: image.height,
        pixels,
    }
}

// 1つ名前をつけた1枚の集まり。
fn one(name: &str, image: Image) -> BTreeMap<String, Image> {
    BTreeMap::from([(name.to_string(), image)])
}

// 見本のフォルダを作る。2×2 の灰色の入力を、全面を赤で塗る操作列で塗ると、全画素が (255, 0, 0, 255) になる。expected があれば、その絵を見本として置く。ops が false なら操作列は置かない。
fn write_case(golden: &Path, name: &str, expected: Option<&Image>, ops: bool) {
    let case = golden.join(name);
    fs::create_dir_all(&case).unwrap_or_else(|error| panic!("作れません: {error}"));
    write_png(&case.join(INPUT_FILE), &flat(2, 2, [10, 20, 30, 255]));
    if ops {
        let text = r##"{"op":"region_add","region":{"id":"r1","polygon":[[0,0],[2,0],[2,2],[0,2]],"feather":0}}
{"op":"fill","region":"r1","color":"#ff0000"}
"##;
        fs::write(case.join(OPS_FILE), text).unwrap_or_else(|error| panic!("書けません: {error}"));
    }
    if let Some(image) = expected {
        write_png(&case.join(EXPECTED_FILE), image);
    }
}

// 絵を PNG として書く。
fn write_png(path: &Path, image: &Image) {
    let file = fs::File::create(path).unwrap_or_else(|error| panic!("作れません: {error}"));
    let mut encoder = png::Encoder::new(file, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .unwrap_or_else(|error| panic!("ヘッダを書けません: {error}"));
    writer
        .write_image_data(&image.pixels)
        .unwrap_or_else(|error| panic!("画素を書けません: {error}"));
}

#[test]
fn 同じ絵は一致する() {
    let image = flat(3, 2, [10, 20, 30, 255]);

    assert_eq!(compare_images("a", &image, &image), None);
}

#[test]
fn 各チャンネルの差が1以内なら一致する() {
    let base = flat(3, 2, [10, 20, 30, 255]);

    for channel in 0..4 {
        for delta in [-1, 1] {
            let near = nudged(&base, 4, channel, delta);

            assert_eq!(compare_images("a", &base, &near), None, "{channel} {delta}");
        }
    }
}

#[test]
fn 差が2以上のチャンネルは食い違いとして場所と大きさを返す() {
    let base = flat(3, 2, [10, 20, 30, 128]);

    for (channel, letter) in CHANNELS.iter().enumerate() {
        let far = nudged(&base, 4, channel, -2);

        assert_eq!(
            compare_images("a", &base, &far),
            Some(Problem::PixelsDiffer {
                name: "a".to_string(),
                count: 1,
                max: 2,
                first: (1, 1, *letter),
            })
        );
    }
}

#[test]
fn 食い違いは数と最大の差と最初の場所を返す() {
    let base = flat(2, 2, [100, 100, 100, 255]);
    let once = nudged(&base, 1, 2, 5);
    let twice = nudged(&once, 3, 0, -9);

    assert_eq!(
        compare_images("a", &base, &twice),
        Some(Problem::PixelsDiffer {
            name: "a".to_string(),
            count: 2,
            max: 9,
            first: (1, 0, 'B'),
        })
    );
}

#[test]
fn 大きさが違えば画素を比べずに大きさの食い違いを返す() {
    let wide = flat(3, 2, [0, 0, 0, 0]);
    let tall = flat(2, 3, [0, 0, 0, 0]);

    assert_eq!(
        compare_images("a", &wide, &tall),
        Some(Problem::SizeDiffers {
            name: "a".to_string(),
            expected: (3, 2),
            actual: (2, 3),
        })
    );
}

#[test]
fn 見本だけある名前は出力が無い食い違いになる() {
    let expected = one("circle", flat(1, 1, [0, 0, 0, 255]));

    assert_eq!(
        compare_sets(&expected, &BTreeMap::new()),
        vec![Problem::OnlyExpected("circle".to_string())]
    );
}

#[test]
fn 出力だけある名前は見本が無い食い違いになる() {
    let actual = one("circle", flat(1, 1, [0, 0, 0, 255]));

    assert_eq!(
        compare_sets(&BTreeMap::new(), &actual),
        vec![Problem::OnlyActual("circle".to_string())]
    );
}

#[test]
fn 名前が合った絵だけが比べられ_食い違いは名前順に並ぶ() {
    let mut expected = one("b", flat(1, 1, [0, 0, 0, 255]));
    expected.insert("a".to_string(), flat(1, 1, [0, 0, 0, 255]));
    expected.insert("c".to_string(), flat(1, 1, [0, 0, 0, 255]));
    let mut actual = one("b", flat(1, 1, [9, 0, 0, 255]));
    actual.insert("a".to_string(), flat(1, 1, [1, 0, 0, 255]));
    actual.insert("d".to_string(), flat(1, 1, [0, 0, 0, 255]));

    let problems = compare_sets(&expected, &actual);

    assert_eq!(problems.len(), 3, "{}", describe(&problems));
    assert!(matches!(problems[0], Problem::PixelsDiffer { .. }));
    assert_eq!(problems[1], Problem::OnlyExpected("c".to_string()));
    assert_eq!(problems[2], Problem::OnlyActual("d".to_string()));
}

#[test]
fn 見本のフォルダが無くても空でも_食い違いは無い() {
    let temp = TempDir::new("none");
    let empty = temp.path.join("empty");
    fs::create_dir_all(&empty).unwrap_or_else(|error| panic!("作れません: {error}"));

    let missing = check_golden(&temp.path.join("missing"), &temp.path.join("work1"));
    let none = check_golden(&empty, &temp.path.join("work2"));

    assert_eq!(missing, Ok(Vec::new()));
    assert_eq!(none, Ok(Vec::new()));
}

#[test]
fn 操作列を本物の_paint_で動かした絵が見本と一致すれば食い違いは無い() {
    let temp = TempDir::new("match");
    let golden = temp.path.join("golden");
    // 見本は、全面が (255, 0, 0, 255)。±1 までは許す（赤を 1 だけずらしてある）。
    write_case(&golden, "exact", Some(&flat(2, 2, [255, 0, 0, 255])), true);
    write_case(&golden, "near", Some(&flat(2, 2, [254, 1, 0, 254])), true);

    let problems = check_golden(&golden, &temp.path.join("work"));

    assert_eq!(problems, Ok(Vec::new()));
}

#[test]
fn 見本と2以上違う出力は食い違いとして返る() {
    let temp = TempDir::new("differ");
    let golden = temp.path.join("golden");
    write_case(&golden, "far", Some(&flat(2, 2, [253, 0, 0, 255])), true);
    write_case(&golden, "size", Some(&flat(3, 2, [255, 0, 0, 255])), true);

    let problems = check_golden(&golden, &temp.path.join("work")).unwrap_or_default();

    assert_eq!(
        problems,
        vec![
            Problem::PixelsDiffer {
                name: "far".to_string(),
                count: 4,
                max: 2,
                first: (0, 0, 'R'),
            },
            Problem::SizeDiffers {
                name: "size".to_string(),
                expected: (3, 2),
                actual: (2, 2),
            },
        ]
    );
}

#[test]
fn 見本だけの名前と出力だけの名前がフォルダにあれば食い違いとして返る() {
    let temp = TempDir::new("sets");
    let golden = temp.path.join("golden");
    write_case(
        &golden,
        "no_ops",
        Some(&flat(2, 2, [255, 0, 0, 255])),
        false,
    );
    write_case(&golden, "no_expected", None, true);

    let problems = check_golden(&golden, &temp.path.join("work"));

    assert_eq!(
        problems,
        Ok(vec![
            Problem::OnlyActual("no_expected".to_string()),
            Problem::OnlyExpected("no_ops".to_string()),
        ])
    );
}

#[test]
fn 操作列が失敗すれば_paint_のエラーつきで_err() {
    let temp = TempDir::new("broken");
    let golden = temp.path.join("golden");
    write_case(&golden, "bad", Some(&flat(2, 2, [255, 0, 0, 255])), true);
    fs::write(golden.join("bad").join(OPS_FILE), "{\"op\":\"nothing\"}\n")
        .unwrap_or_else(|error| panic!("書けません: {error}"));

    let result = check_golden(&golden, &temp.path.join("work"));

    assert!(result.is_err_and(|message| message.contains("apply")));
}

#[test]
fn 見本の絵は今の出力と各チャンネル1以内で一致する() {
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden");
    let temp = TempDir::new("real");

    let found = case_names(&golden).unwrap_or_default().len();
    let problems = check_golden(&golden, &temp.path)
        .unwrap_or_else(|message| panic!("見本の絵を比べられません: {message}"));

    if found == 0 {
        eprintln!("見本が0個です（tests/golden/ に見本を置くと比べます）");
    }
    assert!(problems.is_empty(), "\n{}", describe(&problems));
}
