//! paint-domain: 計算だけのクレート。ファイルにも時刻にも触れない。今は、画像の型（image.rs）、ハッシュ（hash.rs）、色の変換（color.rs）、view の拡大・縮小の計算（view.rs）。

// color は、sRGB と線形の色の変換。hash は、内容から決まる短い指紋（ハッシュ）を作る。image は、画像の型。view は、切り出して拡大・縮小する計算。
pub mod color;
pub mod hash;
pub mod image;
pub mod pick;
pub mod view;
