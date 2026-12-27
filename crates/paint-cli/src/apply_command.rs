use crate::failure::Failure;
use paint_infra::fs_io::read_file_limited;
use paint_infra::fs_store::{FsReader, FsStore};
use paint_infra::ops_json::parse_ops;
use paint_usecase::apply::{Applied, ApplyRequest, Step, apply, apply_preview};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const MAX_OPS_BYTES: u64 = 64 * 1024 * 1024;

pub struct ApplyCommand {
    pub dry_run: bool,
    pub expected_revision: Option<u64>,
    pub file: PathBuf,
}

pub fn run_apply(command: &ApplyCommand) -> Result<(), Failure> {
    let bytes = read_file_limited(&command.file, MAX_OPS_BYTES)?;
    let request = ApplyRequest {
        expected_revision: command.expected_revision,
        ops: parse_ops(&bytes)?,
    };

    if command.dry_run {
        run_preview(&request)
    } else {
        run_write(&request)
    }
}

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
        "tiles": preview.map_or(0, |preview| preview.tiles),
    })
}
