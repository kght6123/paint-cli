//! paint-infra（枠だけ。中身は後のブランチで足す）

// fs_io はファイルの読み書きの補助、fs_store は .paint/ への保存（Store の実装）、png_codec は PNG の読み込み、project_json は保存する JSON の形。
// color_space は、入力の PNG・JPEG が sRGB と確認できるかを調べる（警告の元）。
pub mod color_space;
// diffs は、diff の画像を .paint/diffs/ に書く。
pub mod diffs;
// exif は JPEG の向き、jpeg_codec は JPEG の読み込み、input_codec は PNG と JPEG を先頭のバイトで見分けて読む入口。
pub mod exif;
pub mod fs_io;
pub mod fs_store;
pub mod input_codec;
pub mod jpeg_codec;
// log_json は、再生するログ（log.ndjson）の読み方。
pub mod log_json;
pub mod ops_json;
pub mod png_codec;
pub mod project_json;
// views は、view の画像と記録を .paint/views/ に書く。
pub mod views;
// watcher は、project.json の変更を更新時刻のポーリングで知る（paint serve の SSE 用）。
pub mod watcher;

// テストのときだけ読み込む。テスト用の一時フォルダ（Drop で片付ける）。
#[cfg(test)]
mod test_dir;
// テスト用の JPEG を、バイト列から組み立てる。
#[cfg(test)]
mod test_jpeg;
