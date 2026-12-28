//! paint-web: 閲覧専用の HTTP（paint serve）。読み取りのユースケースだけを呼び、書き込みの口は持たない。paint-infra は知らない。
//! 127.0.0.1 の待ち受け・Host の検証・GET と HEAD だけを通す決まり（この変更は、HTTP の読み書きと検査まで。待ち受けは次の変更）は、ここに置く（DESIGN.md §7）。

// app は道ごとの返事、guard は Host とメソッドの検査、http はリクエストの読み取りと返事の書き出し。
pub mod app;
pub mod guard;
pub mod http;
