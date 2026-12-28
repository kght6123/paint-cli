// paint apply の組み立て。ファイルを読み、本物の保存先を開いて、usecase を呼び、JSON を 1 行出す。
use crate::failure::Failure;
use paint_infra::fs_io::read_file_limited;
use paint_infra::fs_store::{FsReader, FsStore};
use paint_infra::ops_json::parse_ops;
use paint_usecase::apply::{Applied, ApplyRequest, Step, apply, apply_preview};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

// 読む前に長さを見る上限（64 MiB）。大きすぎるファイルは引数エラー。
const MAX_OPS_BYTES: u64 = 64 * 1024 * 1024;

// main.rs が読んだ引数。
pub struct ApplyCommand {
    pub dry_run: bool,
    pub expected_revision: Option<u64>,
    pub file: PathBuf,
}

pub fn run_apply(command: &ApplyCommand) -> Result<(), Failure> {
    let bytes = read_file_limited(&command.file, MAX_OPS_BYTES)?;
    let request = ApplyRequest {
        expected_revision: command.expected_revision,
        // 全部の行を読み切ってから保存先を開くので、書き方の誤りは何も計算せずに断る。
        ops: parse_ops(&bytes)?,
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
