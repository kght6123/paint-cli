use crate::error::Error;
use crate::filter::{FilterName, Scope};
// Flip は、裏返しの向きの enum（paint-domain の clone.rs にある）。LogLine::Clone の項目の型に使う。
use paint_domain::clone::Flip;
use paint_domain::fill::Rgba;
// Shape は、gradient の色の位置の決め方（Linear か Radial の列挙）。ログに残す。use は他のファイルの名前を使えるようにする（説明済み）。
use paint_domain::gradient::Shape;
// Place は、外部の画像を貼る長方形。ログに残す。
use paint_domain::patch::Place;
use paint_domain::region::Point;

// const は、変わらない値（定数）。保存するファイルの形式の版。形を変えたら上げる。
pub const FORMAT_VERSION: u32 = 1;

// 画像1枚の参照。blob は画素のファイルの名前（BLAKE3 のハッシュ）、幅と高さは画素を読むときに要る。
// フィールドに pub があるので、外から直接作ったり読んだりできる。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImageRef {
    pub blob: String,
    pub height: u32,
    pub width: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LogLine {
    // ログの1行。形ごとに持つ値が違う。名前つきの { } で持つ形も作れる。形は名前順に並べる（clippy の決まり）。
    // Checkpoint は checkpoint の操作。いまの状態に付けた id（cp-0001 の形）と名前、そのとき残した画像。あとで apply がリプレイできる形（画像は、リプレイで同じ画像になったかの確かめに使う）。
    // 形は名前順（Checkpoint, Fill, Header, Init, PatchExternal, PatchSelf, RegionAdd）。
    // name は Option<String>。付けなければ None。
    Checkpoint {
        id: String,
        image: ImageRef,
        name: Option<String>,
        seq: u64,
    },
    // Fill は fill の操作。どの範囲（id）に、どの色を塗って、できた画像（blob）は何か。あとで apply がリプレイできる形。
    // color の Rgba は、赤・緑・青・透明度の 4 バイト。ログに書くときは #rrggbbaa の文字にする。
    Fill {
        color: Rgba,
        image: ImageRef,
        region: String,
        seq: u64,
    },
    // filter の操作。name の仕上げを、scope（範囲か全体）に strength でかけて、できた画像が image。あとで apply がリプレイできる形。
    Filter {
        image: ImageRef,
        name: FilterName,
        scope: Scope,
        seq: u64,
        strength: u32,
    },
    // clone の操作。範囲 region に、source の点が dest の点に重なるように写して、できた画像が image。rotate（度）と flip は常に書く。あとで apply がリプレイできる形。
    // Clone { ... } は enum の 1 つの形で、名前つきの値を持つ（Fill・Gradient と同じ）。形の名前の Clone は、derive(Clone) の機能の Clone とは別のもの（LogLine::Clone と書けば形）。
    // 足したので、LogLine を match する所には、腕を足さないとコンパイルできない。
    Clone {
        // Point は (f64, f64) の組。dest は、写す先の点（source の点がここに重なる）。
        dest: Point,
        // Flip は、裏返しの向き（none・horizontal・vertical のどれか）。
        flip: Flip,
        // image・region・seq は Fill と同じ（説明済み）。
        image: ImageRef,
        region: String,
        // f64 は小数。rotate は、回す角度（度）。
        rotate: f64,
        seq: u64,
        // source は、写す元の点。
        source: Point,
    },
    // gradient の操作。範囲 region を、colors を start から end まで並べた色で塗って、できた画像が image。shape は色の位置の決め方（常に書く）。あとで apply がリプレイできる形。
    // Gradient { ... } は enum の 1 つの形で、名前つきの値を持つ（Fill と同じ）。足したら、LogLine を match する所に腕を足さないとコンパイルできない。
    Gradient {
        // Vec<Rgba> は、色の並び（2〜16 個）。
        colors: Vec<Rgba>,
        // Point は (f64, f64) の組。end は終わりの座標。
        end: Point,
        // できた画像の参照。
        image: ImageRef,
        // 塗った範囲の id。
        region: String,
        // ログの通し番号。
        seq: u64,
        // 色の位置の決め方。
        shape: Shape,
        // 始まりの座標。
        start: Point,
    },
    // Header は先頭の行（形式の版・アプリの版・入力画像のハッシュ）。Init は init の操作で、通し番号 seq を持つ。
    // u64 は 64 ビットの符号なしの整数。
    Header {
        app_version: String,
        format: u32,
        input_blake3: String,
    },
    Init {
        image: ImageRef,
        seq: u64,
    },
    // patch --from external の操作。範囲 region の窓に、外部の画像（source、blob に写してある）を place に拡大・縮小して重ねて、できた画像が image。元のファイルのパスは持たない（blob があれば、--blobs でリプレイできる）。
    // 形は名前順（Fill, Header, Init, PatchExternal, PatchSelf, RegionAdd）。
    PatchExternal {
        image: ImageRef,
        // Place は Clone と Debug と PartialEq を持つので、LogLine の derive にそのまま入る。
        place: Place,
        region: String,
        seq: u64,
        // 外部の画像の参照（blob の名前・幅・高さ）。元のファイルのパスは持たない。
        source: ImageRef,
    },
    // patch --from self の操作。範囲 region の窓に、画像の中の別の場所（コピー先 + offset）の画素を重ねて、できた画像が image。あとで apply がリプレイできる形。
    PatchSelf {
        image: ImageRef,
        offset: (i32, i32),
        region: String,
        seq: u64,
    },
    // region add の操作。範囲（id・多角形・ぼかし）をそのまま持つ。あとで apply がリプレイできる形。
    // 名前つきの { } で持つ形。region は範囲そのもの、seq は通し番号。
    RegionAdd {
        region: Region,
        seq: u64,
    },
    // rollback の操作。戻した状態に付けた新しい id と、戻し元（restored_from）のチェックポイントの id、戻した画像。あとで apply がリプレイできる形（別環境で `rollback cp-0001` を再生する）。
    // 形は名前順（Checkpoint, Fill, Header, Init, PatchExternal, PatchSelf, RegionAdd, Rollback）。
    Rollback {
        id: String,
        image: ImageRef,
        restored_from: String,
        seq: u64,
    },
    // smudge の操作。筆が通る元の点・太さ（筆の直径）・strength と、できた画像。曲線は、リプレイが同じ計算でもう一度作る。
    Smudge {
        // image はできた画像の参照。
        image: ImageRef,
        // points は元の点（Vec）。曲線にする前のまま持つ。
        points: Vec<Point>,
        // region は --region の範囲の id。省くと None（ログには書かない）。
        region: Option<String>,
        // seq は通し番号（u64。説明済み）。
        seq: u64,
        // strength と width は小数（f64）。f64 を持つので、この enum の derive は PartialEq まで（Eq は付けない。説明済み）。
        strength: f64,
        width: f64,
    },
    // stroke の操作。曲線の元の点・太さ・色・ぼかしと、できた画像。曲線の折れ線は、リプレイが同じ計算でもう一度作る。
    // Stroke { ... } も、名前つきのフィールドを持つ形（ほかの形と同じ）。color は色、points は点の並び（Vec）、widths は太さの並び（Vec）。
    Stroke {
        color: Rgba,
        feather: f64,
        image: ImageRef,
        points: Vec<Point>,
        region: Option<String>,
        seq: u64,
        widths: Vec<f64>,
    },
}

// 範囲（region）。id は r1、r2… の順。polygon は閉じた多角形の頂点（画像の座標、f64）、feather はぼかしの σ（画素）。画像は変わらないので、blob は持たない。
#[derive(Clone, Debug, PartialEq)]
// derive から Eq を外している。f64（小数）は、NaN があるので Eq（全部の値が自分と等しい）を名乗れない。PartialEq だけ付ける。
pub struct Region {
    pub feather: f64,
    pub id: String,
    pub polygon: Vec<Point>,
}

// チェックポイント。ある時点の状態（画像と範囲の一覧）を残したもの。消さない。id は cp-0001 の形で、増える一方。
// seq は、これを作った操作のログの通し番号、project_revision は、その操作のあとの版。
// restored_from は、rollback が作ったときの、戻し元の id（checkpoint が作ったものは None）。
#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    pub id: String,
    pub image: ImageRef,
    pub name: Option<String>,
    pub project_revision: u64,
    pub regions: Vec<Region>,
    pub restored_from: Option<String>,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
// project.json の中身。これが「いまの状態」の正本。last_seq は、反映済みのログの最後の通し番号。
// project_revision は、状態が変わるたびに上がる番号。
pub struct Project {
    // チェックポイントの一覧（古い順。追記だけで、消さない）。
    pub checkpoints: Vec<Checkpoint>,
    pub image: ImageRef,
    pub last_seq: u64,
    // 次の範囲に振る番号（r の後ろ）。増える一方で、rollback で範囲の一覧が戻っても戻さない（消えた範囲の id を、別の範囲が名乗らないため）。
    pub next_region: u64,
    pub project_revision: u64,
    // 範囲の一覧（正本は project.json のここだけ）。
    // Vec<Region> は、Region を並べて持つ可変長の並び。
    pub regions: Vec<Region>,
}

// リプレイで、画像を取り込む元の約束。保存先（Store）とは別で、読むだけ。
pub trait BlobSource {
    /// リプレイで取り込む画像の元（--blobs の場所）から、名前（ハッシュ）の blob を読む。
    /// # Errors
    /// 無いとき（3）、長さが違う・読めない形のとき（5）。
    fn read_source(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error>;
}

// 保存の約束。中身は paint-infra が実装する。
// &mut self は、呼んだ値を書き換える借り方。保存の順番（blob → ログ → project.json）は、使う側の init が決める。
// 読むだけの約束。Store（書く約束）とは別の trait にして、読むだけのユースケース（export）が、書く道具を受け取らないようにする。
// &self は、読むだけの借り方（書き換えない）。
pub trait ProjectReader {
    /// ハッシュの名前の blob を読む。読む前に、ファイルの長さが expected_len（幅×高さ×4）と同じかを確かめる。
    /// 中身が名前（ハッシュ）と合うかは、使う側（export）が確かめる。
    /// # Errors
    /// blob が無いとき（`Error::NotFound`）、長さが合わないとき（`Error::HashMismatch`）、読めないとき。
    fn read_blob(&self, hash: &str, expected_len: usize) -> Result<Vec<u8>, Error>;

    /// project.json を読む。
    /// # Errors
    /// プロジェクトが無いとき（`Error::NotFound`）、中身が壊れているとき（`Error::Internal`）。
    fn read_project(&self) -> Result<Project, Error>;
}

pub trait Store {
    /// ログのうち、last_seq より後ろの行（未確定）と、改行で終わらない最後の行を捨てる。書き込みの前に呼ぶ。
    /// # Errors
    /// 確定している範囲のログが壊れているとき、切り詰められないとき。
    fn discard_unconfirmed(&mut self, last_seq: u64) -> Result<(), Error>;

    /// ログ（log.ndjson）に1行足す。
    /// # Errors
    /// 書き込めないとき。
    // Result<(), Error> の () は、成功しても返す値は無いという意味。
    fn append_log(&mut self, line: &LogLine) -> Result<(), Error>;

    /// 組み立てた保存を確定する。init の最後（project.json のあと）に呼ぶ。
    /// 確定の前に失敗したときは、できかけの保存を残さない。確定した後でだけ、本物の名前で見える。
    /// # Errors
    /// 確定できないとき。
    fn commit(&mut self) -> Result<(), Error>;

    /// 画素を、ハッシュの名前で blobs に置く。
    /// # Errors
    /// 書き込めないとき。
    fn put_blob(&mut self, hash: &str, pixels: &[u8]) -> Result<(), Error>;

    /// project.json を書き換える。最後に呼ぶ。
    /// # Errors
    /// 書き込めないとき。
    fn write_project(&mut self, project: &Project) -> Result<(), Error>;
}

// 範囲の id（r1 など）から、番号（1）を取り出す。r と 10 進の数字だけの名前でなければ None。
#[must_use]
pub fn region_number(id: &str) -> Option<u64> {
    // strip_prefix は、先頭を外した残りを Some で返す（合わなければ None）。
    id.strip_prefix('r')
        // filter は、条件に合わない値を None にする。bytes().all(...) は、全部のバイトが 10 進の数字か。+ や - が付いた書き方（parse は受け付ける）は、数字だけではないので、ここで外す。
        .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
        // and_then は、Some のときだけ次の計算を続ける。parse は文字を数にし、ok() は失敗を None にする（数が大きすぎる場合も None）。
        .and_then(|digits| digits.parse().ok())
}

// チェックポイントの id（cp-0001 など）から、番号（1）を取り出す。cp- と 10 進の数字だけの名前でなければ None。
#[must_use]
pub fn checkpoint_number(id: &str) -> Option<u64> {
    // region_number と同じ形。先頭が cp- で、残りが数字だけなら、その数。
    id.strip_prefix("cp-")
        .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|digits| digits.parse().ok())
}
