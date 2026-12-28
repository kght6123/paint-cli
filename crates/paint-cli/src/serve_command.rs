// paint serve の組み立て。プロジェクトがあるかを確かめ、paint-web のサーバーを開き、起動の 1 行を出して、受け付けを続ける。
use crate::failure::Failure;
use paint_infra::fs_store::FsReader;
use paint_usecase::error::Error;
use paint_web::app::route;
use paint_web::server::{Config, Handler, Server};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

/// paint serve [--allow-host 名前…] [--port 番号]: 閲覧専用の Web プレビューを 127.0.0.1 で起動する。終わるのは、止められたときだけ。
/// 標準出力の 1 行は、起動したことと、使える URL・許可する Host の知らせ。
/// # Errors
/// .paint が無い（3）、書く paint がロックを持っている（4）、ポートが使われているなど待ち受けられない（1）。
pub fn run_serve(config: &Config) -> Result<(), Failure> {
    // プロジェクトが無いのに起動しないための確かめ。共有ロックは、確かめたらすぐ放す（リクエストのたびに短く取り直す）。
    let () = ensure_project()?;
    let handler: Handler = Arc::new(route);
    let server = Server::bind(config, handler)
        .map_err(|error| Error::Internal(format!("待ち受けられません: {error}")))?;
    let port = server.addr().port();
    let line = json!({
        "command": "serve",
        "host": "127.0.0.1",
        "port": port,
        "url": format!("http://127.0.0.1:{port}/"),
        "allow_hosts": config.allow_hosts,
    });

    println!("{line}");
    server.run();
    Ok(())
}

// .paint を読むために開いて、すぐ閉じる。無ければ「対象なし」（3）、書く paint がロックを持っていれば「競合」（4）。
fn ensure_project() -> Result<(), Error> {
    FsReader::open(Path::new(".")).map(|_reader| ())
}
