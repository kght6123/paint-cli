//! paint-usecase: 1コマンド1ファイルのユースケースを置く。今は、init と export と view と pick と region と fill と patch と checkpoint と rollback と diff と apply、操作の記録（record.rs）、エラーの種類（error.rs）、画像の読み書きと保存の約束（codec.rs、store.rs）。

// codec は画像の読み込みの trait、store は保存の trait と保存する中身の型、init は init コマンドのユースケース。
// checkpoint は checkpoint コマンドのユースケース（いまの状態を、新しい id で残す）。
pub mod apply;
// browse は、paint serve が使う閲覧用の読み取り（いまの状態かチェックポイントの絵を PNG にする）。
pub mod browse;
pub mod checkpoint;
// clone は clone コマンドのユースケース（範囲に、絵の別の場所を回したり裏返したりして写して、新しい画像にする）。
// pub mod 名前; は、同じ名前のファイル（clone.rs）を、このクレートの部品として公開する（説明済み）。
pub mod clone;
pub mod codec;
// diff は diff コマンドのユースケース（2 つのチェックポイントを比べて、読むだけで、見比べる画像を記録する）。
pub mod diff;
pub mod error;
// export は export コマンドのユースケース。
pub mod export;
// fill は fill コマンドのユースケース（範囲を単色で塗って、新しい画像にする）。
pub mod fill;
pub mod filter;
// gradient は gradient コマンドのユースケース（範囲を、移り変わる色で塗って、新しい画像にする）。
// pub mod 名前; は、同じ名前のファイル（gradient.rs）を、このクレートの部品として公開する（説明済み）。
pub mod gradient;
pub mod init;
// op は、apply とリプレイで使う、操作 1 つ分の型と実行。
pub mod op;
// patch は patch コマンドのユースケース（範囲の窓に、ほかの画素を重ねて、新しい画像にする）。
pub mod patch;
// pick は pick コマンドのユースケース（読むだけで、1 画素の色を返す）。
pub mod pick;
// record は、操作を1つ記録する部品（blob → ログ → project.json の順）。
pub mod record;
// region は region add コマンドのユースケース（範囲を project.json に足す）。
pub mod region;
// replay は、ログの再生（paint apply --blobs）のユースケース。
pub mod replay;
// rollback は rollback コマンドのユースケース（チェックポイントの状態へ戻して、新しい id で残す）。
pub mod rollback;
// smudge は smudge コマンドのユースケース（線に沿って色を引きのばして、新しい画像にする）。
// pub mod は、モジュール（ファイル smudge.rs）を、外にも見せる（説明済み）。名前順に並べる。
pub mod smudge;
mod staging;
pub mod store;
// stroke は stroke コマンドのユースケース（太さの変わるなめらかな線を引いて、新しい画像にする）。
pub mod stroke;
// view は view コマンドのユースケース（読むだけで、切り出して拡大・縮小した画像を記録する）。
pub mod view;
// view_map は、--view の座標（view の画像の座標）を絵の座標に直す純粋な計算（記録の原点と倍率だけを使う）。
pub mod view_map;
// watch は、project.json の変更を知る約束（paint serve の SSE が使う）。実装は paint-infra。
pub mod watch;

// pub use は、別のクレートの名前を、ここから使えるように出し直す（再公開）。
// paint-infra は paint-domain に直接つながらない（依存の向きの決まり）ので、画像の型は usecase を通して使う。
// clone の裏返しの向きも、同じ理由でここから出す。
// pub use は、他のクレートの名前の再公開（説明済み）。Flip は、裏返しの向き（none・horizontal・vertical）の enum。
pub use paint_domain::clone::Flip;
// fill の色の型と、色の文字の読み書きも、同じ理由でここから出す。
pub use paint_domain::fill::{ColorError, Rgba, format_color, parse_color};
// gradient の色の並べ方（linear か radial）も、同じ理由でここから出す。
// pub use は、他のクレートの名前を、ここの名前として再公開する（説明済み）。
pub use paint_domain::gradient::Shape;
pub use paint_domain::hash::blake3_hex;
pub use paint_domain::image::{Image, ImageError, MAX_BYTES};
// view の引数の型も、paint-cli が domain に直接つながらないように、ここから出す。
// patch external の貼る長方形（Place）も、同じ理由でここから出す。
// 外部の画像の大きさの上限（復号後の画素列、バイト）も、paint-cli と paint-infra が読み込みの上限に使うので、ここから出す。
// EXIF の向き（Orientation）の型も、paint-infra が JPEG を読むときに使うので、ここから出す。
pub use paint_domain::orient::Orientation;
pub use paint_domain::patch::{MAX_EXTERNAL_BYTES, Place};
pub use paint_domain::pick::Picked;
// region の引数の型（点と範囲）も、同じ理由でここから出す。
// feather の上限（MAX_FEATHER）も、paint-infra が project.json を読むときの確かめに使うので、ここから出す。
// pub use は、別のクレートの名前を、このクレートの名前として出し直す。
pub use paint_domain::region::{Bounds, MAX_FEATHER, Point};
pub use paint_domain::view::{Bbox, DEFAULT_MAX_SIDE, Sampling, ViewPlan};
