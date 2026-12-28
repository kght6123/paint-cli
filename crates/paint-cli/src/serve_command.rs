// paint serve の組み立て。プロジェクトがあるかを確かめ、paint-web のサーバーを開き、起動の 1 行を出して、受け付けを続ける。
use crate::failure::Failure;
// paint-cli は paint-infra も使ってよい（組み立てる場所）。FsViewer は、.paint を、ロックを取らずに読むだけで開く部品（paint serve の閲覧用）。
use paint_infra::fs_store::FsViewer;
use paint_usecase::error::Error;
// route は、道ごとの返事を作る関数。paint-web の中の関数を、paint-cli から使う。
use paint_web::app::route;
use paint_web::server::{Config, Handler, Server};
use serde_json::json;
use std::path::Path;
// Arc は、値を複数のスレッドで持ち合う入れ物（paint-web の server.rs で説明済み）。
use std::sync::Arc;

/// paint serve [--allow-host 名前…] [--port 番号]: 閲覧専用の Web プレビューを 127.0.0.1 で起動する。終わるのは、止められたときだけ。
/// 標準出力の 1 行は、起動したことと、使える URL・許可する Host の知らせ。
/// # Errors
/// .paint が無い（3）、書く paint がロックを持っている（4）、ポートが使われているなど待ち受けられない（1）。
// /// の説明の下に足した説明。&Config は借りるだけ。Result<(), Failure> の () は、成功しても返す値は無いという意味。
pub fn run_serve(config: &Config) -> Result<(), Failure> {
    // プロジェクトが無いのに起動しないための確かめ。共有ロックは、確かめたらすぐ放す（リクエストのたびに短く取り直す）。
    // let () = は、値が () （何も無い）の結果を受ける書き方。? で失敗ならここで終える。確かめた結果の共有ロックは、ensure_project の中で放す。
    let () = ensure_project()?;
    // 関数 route を、そのまま Arc に入れる（関数も値として渡せる）。: Handler で型を決める。
    let handler: Handler = Arc::new(route);
    // map_err(|error| ...) は、失敗のときだけ別のエラー（paint の Error::Internal、終了コード 1）に変える。
    let server = Server::bind(config, handler)
        .map_err(|error| Error::Internal(format!("待ち受けられません: {error}")))?;
    // addr().port() で、実際に開いたポートを取り出す（--port 0 のとき、OS が選んだ番号）。
    let port = server.addr().port();
    // json!({ ... }) は、JSON を書いたとおりに作る。{port} は format! の中の変数の埋め込み。
    let line = json!({
        "command": "serve",
        "host": "127.0.0.1",
        "port": port,
        "url": format!("http://127.0.0.1:{port}/"),
        "allow_hosts": config.allow_hosts,
    });

    // 1 行を標準出力に出す。E2E は、この 1 行から使うポートを知る。
    println!("{line}");
    // run は、止められるまで戻らない（Ctrl-C などでプロセスごと終わる）。そのあとの Ok(()) は、戻ったとき（テスト以外ではほぼ無い）の成功。
    server.run();
    Ok(())
}

// .paint があるかを確かめるだけ。無ければ「対象なし」（3）。ロックは取らないので、書く paint が動いている間も起動できる（閲覧は書き込みの排他に参加しない）。
// map(|_viewer| ()) は、成功の値（FsViewer）を使わずに () に変える。
fn ensure_project() -> Result<(), Error> {
    FsViewer::open(Path::new(".")).map(|_viewer| ())
}
