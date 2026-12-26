// crate:: は、このクレート（paint-cli）の一番上から数えたパス。
use crate::failure::Failure;
// paint-cli は、本物の部品（paint-infra）を選んで usecase に渡す場所。
use paint_infra::fs_io::{read_file, write_atomic};
use paint_infra::fs_store::FsStore;
use paint_infra::png_codec::PngCodec;
// decode メソッドを使うには、その trait を use で読み込んでおく必要がある。
use paint_usecase::codec::ImageCodec;
use paint_usecase::export::export;
use paint_usecase::init::init;
// json! で標準出力に出す1行を作る。
use serde_json::json;
use std::path::Path;

/// paint init --from <PNG>: PNG を読んで、いまのフォルダに .paint/ を作る。
/// # Errors
/// 入力が無い（3）、PNG として読めない（2）、すでに .paint がある（4）、保存に失敗（1）。
// 順番は、入力を読む → PNG を読む → .paint を作る → 保存。.paint は最後まで作らないので、入力の失敗で .paint が残ることはない。
pub fn run_export(out: &Path) -> Result<(), Failure> {
    let store = FsStore::open(Path::new("."))?;
    let exported = export(&store, &PngCodec)?;
    let line = json!({
        "command": "export",
        "out": out.display().to_string(),
        "width": exported.width,
        "height": exported.height,
    });

    write_atomic(out, &exported.png)?;
    println!("{line}");
    Ok(())
}

pub fn run_init(from: &Path) -> Result<(), Failure> {
    // ? は、Err ならその場で返す。エラーは From で Failure に変わる。
    let bytes = read_file(from)?;
    // PngCodec は中身の無い型。PngCodec.decode(...) で、そのまま呼べる。
    let image = PngCodec.decode(&bytes)?;
    // Path::new(".") は、いまのフォルダ。すでに .paint があれば、ここで競合（終了コード4）になる。
    let mut store = FsStore::create(Path::new("."))?;

    // env!("CARGO_PKG_VERSION") は、ビルドのときに Cargo.toml の version を文字として埋める。ログのヘッダの「アプリの版」になる。
    let project = init(&mut store, env!("CARGO_PKG_VERSION"), &image)?;

    // 結果は標準出力に1行の JSON で出す（画像そのものは出さない）。
    let line = json!({
        "command": "init",
        "blob": project.image.blob,
        "width": project.image.width,
        "height": project.image.height,
        "project_revision": project.project_revision,
    });
    // println! は標準出力に1行出す（eprintln! の標準エラーでないほう）。
    println!("{line}");
    Ok(())
}
