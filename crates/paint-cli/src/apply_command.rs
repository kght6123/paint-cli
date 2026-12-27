// paint apply の組み立て。ファイルを読み、本物の保存先を開いて、usecase を呼び、JSON を 1 行出す。
use crate::failure::Failure;
use paint_infra::fs_io::read_file_limited;
use paint_infra::fs_store::{FsBlobs, FsReader, FsStore, ensure_new_project};
use paint_infra::log_json::parse_log;
use paint_infra::ops_json::parse_ops;
use paint_usecase::apply::{Applied, ApplyRequest, Step, apply, apply_preview};
use paint_usecase::replay::{ReplayRequest, Replayed, replay, replay_preview};
use paint_usecase::store::ImageRef;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

// 読む前に長さを見る上限（64 MiB）。大きすぎるファイルは引数エラー。
const MAX_OPS_BYTES: u64 = 64 * 1024 * 1024;

// main.rs が読んだ引数。
pub struct ApplyCommand {
    // --blobs があれば再生、無ければ操作の実行。
    pub blobs: Option<PathBuf>,
    pub dry_run: bool,
    pub expected_revision: Option<u64>,
    pub file: PathBuf,
}

pub fn run_apply(command: &ApplyCommand) -> Result<(), Failure> {
    let bytes = read_file_limited(&command.file, MAX_OPS_BYTES)?;

    // &command.blobs を match すると、中身（PathBuf）も借用で受け取る。
    match &command.blobs {
        Some(blobs) => run_replay(command, &bytes, blobs),
        None => run_ops(command, &bytes),
    }
}

fn run_ops(command: &ApplyCommand, bytes: &[u8]) -> Result<(), Failure> {
    let request = ApplyRequest {
        expected_revision: command.expected_revision,
        // 全部の行を読み切ってから保存先を開くので、書き方の誤りは何も計算せずに断る。
        ops: parse_ops(bytes)?,
    };

    if command.dry_run {
        run_preview(&request)
    } else {
        run_write(&request)
    }
}

// --dry-run は、読むだけの保存先（共有ロック）を使う。
fn run_preview(request: &ApplyRequest) -> Result<(), Failure> {
    let store = FsReader::open(Path::new("."))?;
    let applied = apply_preview(&store, request)?;
    println!("{}", preview_line(&applied));
    Ok(())
}

fn run_write(request: &ApplyRequest) -> Result<(), Failure> {
    let mut store = FsStore::open(Path::new("."))?;
    let applied = apply(&mut store, request)?;
    println!("{}", applied_line(&applied));
    Ok(())
}

// 再生は空の場所で行うので、比べる版が無い。--blobs の相対パスは、いまのフォルダが基準（そのまま開けばそうなる）。
fn run_replay(command: &ApplyCommand, bytes: &[u8], blobs: &Path) -> Result<(), Failure> {
    if command.expected_revision.is_some() {
        return Err(Failure::Usage(
            "--blobs（空の場所での再生）には、--expected-revision を使えません".to_string(),
        ));
    }
    let log = parse_log(bytes)?;
    let source = FsBlobs::open(blobs, Path::new("."))?;
    let request = ReplayRequest {
        // env! は、ビルドのときの環境変数を文字にするマクロ。ここは Cargo.toml の version。
        app_version: env!("CARGO_PKG_VERSION"),
        log: &log,
    };

    if command.dry_run {
        ensure_new_project(Path::new("."))?;
        run_replay_preview(&source, &request)
    } else {
        run_replay_write(&source, &request)
    }
}

// '_ は、借りる長さをコンパイラに任せる書き方。
fn run_replay_preview(source: &FsBlobs, request: &ReplayRequest<'_>) -> Result<(), Failure> {
    let replayed = replay_preview(source, request)?;
    let line = preview_line(&replayed.applied);
    println!("{}", replay_line(line, &replayed, request));
    Ok(())
}

// FsStore::create は、一時フォルダに組み立てる。失敗して抜けると、フォルダごと消えて .paint は残らない。
fn run_replay_write(source: &FsBlobs, request: &ReplayRequest<'_>) -> Result<(), Failure> {
    let mut store = FsStore::create(Path::new("."))?;
    let replayed = replay(&mut store, source, request)?;
    let line = applied_line(&replayed.applied);
    println!("{}", replay_line(line, &replayed, request));
    Ok(())
}

// apply の出力に、再生だけの項目を足す。mut な引数は、受け取った値を書き換えられる。
fn replay_line(mut line: Value, replayed: &Replayed, request: &ReplayRequest<'_>) -> Value {
    let warnings: Vec<Value> = replayed
        .warnings
        .iter()
        .map(|warning| {
            json!({
                "line": warning.line,
                "seq": warning.seq,
                "expected": image_json(&warning.expected),
                "actual": image_json(&warning.actual),
            })
        })
        .collect();

    line["replay"] = json!(true);
    line["warnings"] = json!(warnings);
    line["skipped_line"] = json!(request.log.skipped_line);
    line
}

// 画像の参照（blob・幅・高さ）を JSON にする。
fn image_json(image: &ImageRef) -> Value {
    json!({ "blob": image.blob, "width": image.width, "height": image.height })
}

// 操作ごとの行番号・名前・採番した id。&[Step] は、並びを借りたもの。
fn steps_json(steps: &[Step]) -> Vec<Value> {
    steps
        .iter()
        .map(|step| json!({ "line": step.line, "op": step.name, "id": step.id }))
        .collect()
}

fn applied_line(applied: &Applied) -> Value {
    json!({
        "command": "apply",
        "dry_run": false,
        "ops": applied.steps.len(),
        "steps": steps_json(&applied.steps),
        "blob": applied.project.image.blob,
        "project_revision": applied.project.project_revision,
    })
}

fn preview_line(applied: &Applied) -> Value {
    let preview = applied.preview();
    // Option の map は、Some のときだけ中身を変える。None は JSON の null になる。
    let bbox = preview.map(|preview| {
        let bbox = preview.bbox;
        json!({ "x": bbox.x, "y": bbox.y, "w": bbox.width, "h": bbox.height })
    });

    json!({
        "command": "apply",
        "dry_run": true,
        "ops": applied.steps.len(),
        "steps": steps_json(&applied.steps),
        "bbox": bbox,
        // map_or(なければの値, 変え方) は、None なら 0。
        "tiles": preview.map_or(0, |preview| preview.tiles),
    })
}
