//! paint-web: 閲覧専用の HTTP（paint serve）。読み取りのユースケースだけを呼び、書き込みの口は持たない。paint-infra は知らない。
//! 127.0.0.1 の待ち受け・Host の検証・GET と HEAD だけを通す決まりは、ここに置く（DESIGN.md §7）。

// api は読み取りの API（/api/…）、assets は埋め込んだ画面、app は道ごとの返事、events は SSE（/api/events）、guard は Host とメソッドの検査、http はリクエストの読み取りと返事の書き出し、server は待ち受けと接続ごとのスレッド。
pub mod api;
pub mod app;
pub mod assets;
pub mod events;
pub mod guard;
pub mod http;
pub mod server;

// テスト用の部品（保存をメモリに差し替える）。
#[cfg(test)]
mod testing;
