//! paint-infra（枠だけ。中身は後のブランチで足す）

pub mod fs_io;
pub mod fs_store;
pub mod png_codec;
pub mod project_json;

#[cfg(test)]
mod test_dir;
