// paint serve の組み立て。プロジェクトがあるかを確かめ、paint-web のサーバーを開き、起動の 1 行を出して、受け付けを続ける。
use crate::failure::Failure;
// paint-cli は paint-infra も使ってよい（組み立てる場所）。FsViewer は、.paint を、ロックを取らずに読むだけで開く部品（paint serve の閲覧用）。
use paint_infra::fs_store::FsViewer;
use paint_infra::png_codec::PngCodec;
// MtimeWatcher は、project.json の更新時刻を調べて変更を知る部品（paint-infra）。
use paint_infra::watcher::MtimeWatcher;
use paint_usecase::error::Error;
// handler は、道ごとの返事を作る関数を組み立てる、paint-web の関数。paint-cli から使う。
use paint_web::app::handler;
// Events は、paint-web の SSE の設定。
use paint_web::events::Events;
use paint_web::server::{Config, Server};
use serde_json::json;
use std::path::Path;
// Arc は、値を複数のスレッドで持ち合う入れ物。
use std::sync::Arc;

/// paint serve [--allow-host 名前…] [--port 番号]: 閲覧専用の Web プレビューを 127.0.0.1 で起動する。終わるのは、止められたときだけ。
/// 標準出力の 1 行は、起動したことと、使える URL・許可する Host の知らせ。
/// # Errors
/// .paint が無い（3）、ポートが使われているなど待ち受けられない（1）。ロックは取らないので、書く paint が動いている間も起動でき、ロックのための 4 は返さない。
// /// の説明の下に足した説明。&Config は借りるだけ。Result<(), Failure> の () は、成功しても返す値は無いという意味。
pub fn run_serve(config: &Config) -> Result<(), Failure> {
    // プロジェクトが無いのに起動しないための確かめ。ロックは取らない（.paint があるかだけを見る。リクエストのたびの読み取りも同じ）。
    // let () = は、値が () （何も無い）の結果を受ける書き方。? で失敗ならここで終える。確かめた結果の FsViewer は、ensure_project の中で捨てる（ロックは持たない）。
    let () = ensure_project()?;
    // 道ごとの返事を作る関数を、paint-web に組み立ててもらう。リクエストのたびに、.paint を読むだけで開き直す関数（FsViewer::open。ロックを取らないので、paint の書き込みと閲覧が邪魔し合わない）と、PNG の読み書き（PngCodec）を渡す。
    let handler = handler(
        || FsViewer::open(Path::new(".")),
        PngCodec,
        // Arc::new(MtimeWatcher::new(...)) で、本物の監視を作り、paint-web には「ProjectWatcher の約束を満たす何か」として渡す（paint-web は paint-infra を知らない。つなぐのは paint-cli）。
        Events::new(Arc::new(MtimeWatcher::new(Path::new(".")))),
    );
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
