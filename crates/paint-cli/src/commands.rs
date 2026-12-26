use crate::failure::Failure;
use paint_infra::fs_io::read_file;
use paint_infra::fs_store::FsStore;
use paint_infra::png_codec::PngCodec;
use paint_usecase::codec::ImageCodec;
use paint_usecase::init::init;
use serde_json::json;
use std::path::Path;

pub fn run_init(from: &Path) -> Result<(), Failure> {
    let bytes = read_file(from)?;
    let image = PngCodec.decode(&bytes)?;
    let mut store = FsStore::create(Path::new("."))?;

    let project = init(&mut store, env!("CARGO_PKG_VERSION"), &image)?;

    let line = json!({
        "command": "init",
        "blob": project.image.blob,
        "width": project.image.width,
        "height": project.image.height,
        "project_revision": project.project_revision,
    });
    println!("{line}");
    Ok(())
}
