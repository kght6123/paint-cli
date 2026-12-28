//! paint-infra（枠だけ。中身は後のブランチで足す）

// fs_io はファイルの読み書きの補助、fs_store は .paint/ への保存（Store の実装）、png_codec は PNG の読み込み、project_json は保存する JSON の形。
// diffs は、diff の画像を .paint/diffs/ に書く。
pub mod diffs;
pub mod fs_io;
pub mod fs_store;
// log_json は、再生するログ（log.ndjson）の読み方。
pub mod log_json;
pub mod ops_json;
pub mod png_codec;
pub mod project_json;
// views は、view の画像と記録を .paint/views/ に書く。
pub mod views;

// テストのときだけ読み込む。テスト用の一時フォルダ（Drop で片付ける）。
#[cfg(test)]
mod test_dir;
