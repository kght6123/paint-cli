//! paint-domain: 計算だけのクレート。ファイルにも時刻にも触れない。今は、画像の型（image.rs）とハッシュ（hash.rs）。

// hash は、内容から決まる短い指紋（ハッシュ）を作る。image は、画像の型。
pub mod color;
pub mod hash;
pub mod image;
pub mod view;
