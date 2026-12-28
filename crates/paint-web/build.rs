//! web/dist（vp build の出力）の全ファイルを、$OUT_DIR/embedded.rs の表（道とバイトの組）にする。
//! dist が無ければ空の表にする（Node が無い環境でも cargo build は通る）。外のクレートも Node も呼ばない。
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn main() -> io::Result<()> {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(io::Error::other)?);
    let out = PathBuf::from(env::var("OUT_DIR").map_err(io::Error::other)?);
    let dist = manifest.join("../../web/dist");
    let mut names = collect(&dist, "")?;
    names.sort();
    let rows: String = names
        .iter()
        .map(|name| {
            let file = dist.join(name.trim_start_matches('/'));
            format!(
                "    ({name:?}, include_bytes!({:?}) as &[u8]),\n",
                file.display().to_string()
            )
        })
        .collect();

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", dist.display());
    fs::write(out.join("embedded.rs"), format!("&[\n{rows}]\n"))
}

/// dir の下の普通のファイルを、「/」で始まる道にして集める。シンボリックリンクは辿らない（dist の外のファイルを入れない）。
fn collect(dir: &Path, prefix: &str) -> io::Result<Vec<String>> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        let name = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        if kind.is_dir() {
            names.extend(collect(&entry.path(), &name)?);
        } else if kind.is_file() {
            names.push(name);
        }
    }

    Ok(names)
}
