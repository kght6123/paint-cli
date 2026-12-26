//! paint-usecase: 1コマンド1ファイルのユースケースを置く。今は、エラーの種類の型（error.rs）だけ。

pub mod codec;
pub mod error;
pub mod init;
pub mod store;

pub use paint_domain::image::{Image, ImageError};
