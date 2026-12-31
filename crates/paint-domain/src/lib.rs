//! paint-domain: 計算だけのクレート。ファイルにも時刻にも触れない。今は、画像の型（image.rs）、色の計算を範囲の濃さで混ぜて 8bit に丸める計算（adjust.rs）、箱のぼかし（box_blur.rs）、filter hdr の色の計算（hdr.rs）、clone の写し方（clone.rs）、diff の比べ方（diff.rs）、ハッシュ（hash.rs）、色の変換（color.rs）、曲線の折れ線（curve.rs）、fill の色の塗り方（fill.rs）、gradient の色の塗り方（gradient.rs）、patch の貼り方（patch.rs）、pick の色の取得と OKLab（pick.rs）、region の被覆率マスク（region.rs）、smudge の色の引きのばし（smudge.rs）、stroke の線の被覆率マスク（stroke.rs）、view の拡大・縮小の計算（view.rs）。

// clone は、絵の別の場所を、回したり裏返したりして範囲に写す計算（元の位置を逆算して、画素の中心に重なればそのまま、重ならなければ双三次で混ぜる）。diff は、2 枚の画像を比べて、変わった画素の数・範囲・差の最大と、見比べる画像を作る計算。color は、sRGB と線形の色の変換。curve は、点を全部通る曲線（centripetal Catmull-Rom）を、ずれ 0.05px 以下の折れ線にする計算（閉じた輪も）。fill は、被覆率マスクで画像に単色を塗る計算（画素ごとに色を重ねる composite と composite_linear も）と、色の文字（#rrggbb）の読み書き。gradient は、2〜16 色を OKLab（アルファを掛けた値）で混ぜて、範囲を移り変わる色で塗る計算。patch は、画像のほかの場所（self）か外部の画像（external、place に拡大・縮小する）の画素を、範囲の窓に重ねる計算。hash は、内容から決まる短い指紋（ハッシュ）を作る。image は、画像の型。pick は、1 画素の色を sRGB・線形・OKLab で返す。region は、多角形の被覆率マスクを作る。smudge は、曲線に沿って筆を進め、運んでいる色で絵を引きのばす計算。stroke は、折れ線と太さの列から、線の被覆率マスクを作る。view は、切り出して拡大・縮小する計算。
pub mod adjust;
mod box_blur;
pub mod clone;
pub mod color;
// pub mod 名前; は、同じ名前のファイル（curve.rs）をモジュールとして外にも見せる（paint-check の lib.rs で説明済み）。
pub mod curve;
pub mod diff;
pub mod fill;
pub mod gradient;
pub mod hash;
pub mod hdr;
pub mod image;
pub mod orient;
pub mod patch;
pub mod pick;
pub mod region;
// smudge.rs も同じ。
pub mod smudge;
// stroke.rs も同じ。
pub mod stroke;
pub mod view;
