//! paint-domain: 計算だけのクレート。ファイルにも時刻にも触れない。今は、画像の型（image.rs）、diff の比べ方（diff.rs）、ハッシュ（hash.rs）、色の変換（color.rs）、fill の色の塗り方（fill.rs）、patch の貼り方（patch.rs）、pick の色の取得と OKLab（pick.rs）、region の被覆率マスク（region.rs）、view の拡大・縮小の計算（view.rs）。

pub mod color;
pub mod diff;
pub mod fill;
pub mod hash;
pub mod image;
pub mod patch;
pub mod pick;
pub mod region;
pub mod view;
