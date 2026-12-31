// paint gradient の計算（DESIGN §5 の「2. region add --smooth と paint gradient」）。範囲の被覆率マスクを使って、画像を、移り変わる色で塗る。ここは計算だけ。
// 色は 2〜16 色を start から end までに等間隔で並べ、間の色は OKLab で混ぜる。混ぜるときはアルファを掛けた値（premultiplied）で混ぜるので、透明へ薄れる塗りでも、間に別の色が出ない。
// 塗り方（範囲のぼかし、アルファ、リニアでの合成）は fill と同じ（fill.rs の composite_linear）。全部同じ色なら、fill と同じ絵になる。

// use と :: は説明済み。use 道::{A, B}; は、同じ場所から複数の名前を取り込む。ここから先の use は全部この形。
use crate::color::srgb_to_linear_f64;
use crate::fill::{LinearPaint, Rgba, composite_linear};
use crate::image::{Image, ImageError};
// pick.rs の OKLab の行列を使う。逆の行列は、ここで作る。
use crate::pick::{TO_LMS, TO_OKLAB, dot, linear_to_oklab};
// MAX_COORD は、region.rs の座標の上限（f64）。座標の絶対値が上限を超えるかを見るのに使う。
use crate::region::{MAX_COORD, Mask, Point};

// 色の数の下限と上限（--colors は 2〜16 色）。
// const は変わらない値（説明済み）。usize は、len() が返す型と同じ、長さや番号に使う整数。MIN_COLORS と MAX_COLORS は同じ形。
const MIN_COLORS: usize = 2;
const MAX_COLORS: usize = 16;

// OKLab → LMS の立方根、LMS の立方根の値 → LMS の行列。pick.rs の行列の逆（コンパイルのときに計算する）。
// const の値は、関数を呼んで作ることもできる。ただし呼べるのは const fn（下の invert）だけで、計算はコンパイルのときに 1 回終わる（実行のたびには計算しない）。
// [[f64; 3]; 3] は、f64 が 3 つの配列を 3 つ並べた配列（3×3 の行列。pick.rs で説明済み）。TO_OKLAB は pick.rs の pub(crate) const で、同じクレートの中から使える。
const FROM_OKLAB: [[f64; 3]; 3] = invert(TO_OKLAB);
// 上と同じ形。TO_LMS の逆行列。
const FROM_LMS: [[f64; 3]; 3] = invert(TO_LMS);

// 色の並べ方の誤り。BadColorCount は色の数が 2〜16 の外、NotFinite は start か end の座標が有限の数でない（NaN・±inf）、SamePoints は start と end が同じ点、Image は結果の画像を作れなかった（内部の誤り）。
// derive は説明済み。Eq と PartialEq は == の比べ方で、テストで結果を assert_eq! で比べるために付ける。Image(ImageError) のように値を持つ形があっても、中の型が比べられるなら付けられる。
#[derive(Debug, Eq, PartialEq)]
// pub enum は、外にも見せる enum（説明済み）。Image(ImageError) は、ImageError を 1 つ包んで持つ形。ほかは値を持たない形。
pub enum GradientError {
    BadColorCount,
    Image(ImageError),
    NotFinite,
    // OutOfRange は、座標の絶対値が上限を超えたことを表す形（値は持たない）。形は名前の順に並べる（curve.rs と同じ）。
    OutOfRange,
    SamePoints,
}

// 色の位置（t）の決め方。Linear は start → end の向きの射影、Radial は start を中心、end までの距離を半径とする円。
// Clone と Copy は、複製とコピー（説明済み）。中身を持たない形だけの enum なので付けられる。Copy があるので、値を渡したあとも同じ変数を使える。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shape {
    Linear,
    Radial,
}

// 並べる色 1 つ。color は指定された 8bit の色（端と同じ色の所で、そのまま使う）。premultiplied は、OKLab の L・a・b にアルファを掛けた 3 つと、アルファ（0.0〜1.0）。
// struct は名前のついた値をまとめる型（説明済み）。pub が付かないので、このファイルの中だけで使える。color は Rgba（8bit の 4 バイトの配列の別名）、premultiplied は f64 が 4 つの配列。
struct Stop {
    color: Rgba,
    premultiplied: [f64; 4],
}

// 色の位置を決める軸。size は、Linear では start → end の長さの 2 乗、Radial では半径。
// 同じ形の struct。Point は (f64, f64) の組の別名（region.rs）。shape は上の enum Shape の値。
struct Axis {
    delta: Point,
    shape: Shape,
    size: f64,
    start: Point,
}

// impl 型 { } は、その型の関数をまとめて書く所（説明済み）。
impl Stop {
    // 8bit の色を、線形にして OKLab に直し、アルファを掛ける。
    // new は self を取らない関数（関連関数）。Stop::new(色) のように、型の名前に :: をつけて呼ぶ。Self は、いま impl している型（Stop）のこと（説明済み）。
    fn new(color: Rgba) -> Self {
        // color[0] は配列の 0 番目（番号は 0 から）。[a, b, c].map(関数) は、配列の各要素に関数を当てて、同じ長さの新しい配列にする。関数は、() を付けずに名前だけ渡せる。赤・緑・青の 8bit を、線形の f64 にする。
        let linear = [color[0], color[1], color[2]].map(srgb_to_linear_f64);
        // f64::from(u8) は、失敗しない広げる変換（説明済み）。255 で割って 0.0〜1.0 の透明度にする。
        let alpha = f64::from(color[3]) / 255.0;
        // let [l, a, b] = 配列; は、3 つの要素を 3 つの変数に分ける（説明済み）。linear_to_oklab は pick.rs の関数で、線形の赤・緑・青を OKLab の L・a・b にする。
        let [l, a, b] = linear_to_oklab(linear);

        // Self { 項目: 値, ... } で値を作る。color, は color: color の省略（同じ名前の変数をそのまま渡す）。
        Self {
            color,
            // [ ... ] は f64 が 4 つの配列。OKLab の L・a・b にアルファを掛けた 3 つと、アルファそのもの。
            premultiplied: [l * alpha, a * alpha, b * alpha, alpha],
        }
    }
}

// 同じ形の impl。
impl Axis {
    // 引数の型に別名 Point をそのまま使える（中身は (f64, f64)）。
    fn new(shape: Shape, start: Point, end: Point) -> Self {
        // 組 (a, b) の 1 つ目は .0、2 つ目は .1 で読む（region.rs で説明済み）。(式, 式) は、新しい組を作る。delta は start から end への差。
        let delta = (end.0 - start.0, end.1 - start.1);
        // match は値になる式。選ばれた腕の値が size に入る（全部の形を書く）。
        let size = match shape {
            // 腕 形 => 式, は、形が合ったときの値。ここは start → end の長さの 2 乗（√ を取らず、掛け算と足し算だけで足りる）。
            Shape::Linear => delta.0 * delta.0 + delta.1 * delta.1,
            // libm::hypot(a, b) は √(a² + b²)。libm は、どの環境でも同じ結果になる数学の関数のクレート（34 で説明済み）。
            Shape::Radial => libm::hypot(delta.0, delta.1),
        };

        // Self { delta, shape, size, start } は、項目と同じ名前の変数を、名前だけで渡す省略（Stop と同じ）。
        Self {
            delta,
            shape,
            size,
            start,
        }
    }

    // 画素 (x, y) の色の位置（0.0〜1.0）。画素の中心 (x + 0.5, y + 0.5) で決める。手前と先、円の外は、端に収める。
    // &self は、呼んだ値を借りる（読むだけ。説明済み）。self.start のように、. で項目を読む。
    fn position(&self, x: u32, y: u32) -> f64 {
        // f64::from(x) は u32 を f64 に広げる。self.start.0 は、項目 start（組）の 1 つ目。(a, b) で新しい組を作る。画素の中心から start までの差。
        let from_start = (
            f64::from(x) + 0.5 - self.start.0,
            f64::from(y) + 0.5 - self.start.1,
        );
        // match self.shape は、軸の形（Linear か Radial）で式を分ける。選ばれた腕の値が t に入る。
        let t = match self.shape {
            // 腕が複数行のときは { } で囲む。最後の式（; なし）がその腕の値。差と向きの内積を長さの 2 乗で割ると、start → end の上の位置（start が 0.0、end が 1.0）になる。
            Shape::Linear => {
                (from_start.0 * self.delta.0 + from_start.1 * self.delta.1) / self.size
            }
            // Radial は、中心（start）からの距離を、半径で割る。
            Shape::Radial => libm::hypot(from_start.0, from_start.1) / self.size,
        };

        // clamp は、範囲の外の値を端に寄せる（説明済み）。; が無い最後の式が戻り値。
        t.clamp(0.0, 1.0)
    }
}

/// 画像のうち、マスクが 0 でない画素に、`colors` を `start` から `end` までに等間隔で並べた色を重ねる（source-over）。重ね方は `fill_image` と同じ。
/// `Shape::Linear` は `start` から `end` への向きに変わり、その手前と先は端の色。`Shape::Radial` は `start` を中心、`end` までの距離を半径とする円で、外は最後の色。
/// 間の色は、OKLab にアルファを掛けた値で混ぜる。全部同じ色なら、`fill_image` と同じ絵になる。マスクが 0 の画素は、バイトを 1 つも変えない。
/// # Errors
/// 色の数が 2〜16 の外のとき、`start` か `end` の座標が有限の数でないとき・絶対値が `MAX_COORD` を超えるとき、`start` と `end` が同じ点のとき、画像を作れないとき。
// &Image と &Mask は借りる。&[Rgba] は Rgba の並び（スライス）を借りる型で、Vec や配列からも渡せる。Shape と Point は値で受け取る（どちらも Copy）。成功すれば新しい Image、失敗すれば GradientError。
pub fn gradient_image(
    image: &Image,
    mask: &Mask,
    colors: &[Rgba],
    shape: Shape,
    start: Point,
    end: Point,
) -> Result<Image, GradientError> {
    // 引数の確かめは check_gradient に分けた（paint gradient の --dry-run も同じ確かめを使う）。
    // check_gradient は成功のとき Ok(()) を返す。() は「中身が無い」値。let () = は、その () を受けて捨てる書き方で、? は Err ならここで関数を抜けて返す（説明済み）。
    let () = check_gradient(colors, start, end)?;
    // 左の型 Vec<Stop> が、collect の集め先を決める（説明済み）。|color| は借りた Rgba で、*color で値を取り出す。Stop::new で、1 色ずつ OKLab の値にする。
    let stops: Vec<Stop> = colors.iter().map(|color| Stop::new(*color)).collect();
    // Axis::new は、上の関連関数。
    let axis = Axis::new(shape, start, end);

    // composite_linear は fill.rs の関数。3 つ目の引数のクロージャが、範囲の中の画素ごとに呼ばれる。|x, y, table| は、画素の位置と、線形の値の表を受け取る。外の変数 stops と axis を借りて使える。
    // 式の最後の .map_err(GradientError::Image) は、Err の中身だけを変える（説明済み）。形の名前を関数として渡して、ImageError を GradientError::Image(..) に包む。
    composite_linear(image, mask, |x, y, table| {
        // Some(値) は「重ねる色がある」。全部の画素に色があるので、いつも Some。&stops は Vec<Stop> を &[Stop] として借りる。
        Some(color_at(&stops, axis.position(x, y), table))
    })
    .map_err(GradientError::Image)
}

/// 色の数・座標・向きの確かめ。`gradient_image` が最初にする確かめと同じで、画像を作らずに、頼み方の誤りだけを返す。
/// # Errors
/// 色の数が 2〜16 の外のとき、`start` か `end` の座標が有限の数でないとき・絶対値が `MAX_COORD` を超えるとき、`start` と `end` が同じ点のとき。
// pub は外のファイルからも呼べる印。Result<(), E> は、成功のときに返す値が () （何も無い）の Result。確かめるだけで、返す値が無いときに使う。
pub fn check_gradient(colors: &[Rgba], start: Point, end: Point) -> Result<(), GradientError> {
    // ! は「でない」。MIN_COLORS..=MAX_COLORS は、2 から 16 までの範囲（..= は終わりを含む）。contains(&値) は、範囲に値が入るか。範囲の外なら、次の行で抜ける。
    if !(MIN_COLORS..=MAX_COLORS).contains(&colors.len()) {
        // return 値 は、その場で関数を抜けて値を返す。ここは失敗の Err(形)。
        return Err(GradientError::BadColorCount);
    }
    // 4 つの座標の配列を作り、iter().all(|v| 条件) で全部が有限か見る。v は借りた f64 で、is_finite() は NaN でも ±inf でもない数なら true。前の ! で、1 つでも有限でなければ入る。
    if ![start.0, start.1, end.0, end.1]
        .iter()
        .all(|v| v.is_finite())
    {
        return Err(GradientError::NotFinite);
    }
    // 座標の絶対値が MAX_COORD（region add と同じ上限）を超えたら断る。
    // any(|v| 条件) は、1 つでも条件が true なら true（curve.rs で説明済み。all は「全部」、any は「どれか 1 つ」）。v は借りた f64 で、abs() は絶対値（curve.rs で説明済み）。
    // 絶対値を上限と比べるので、正の側も負の側も 1 回の比べで見られる。超えていたら、Err(..) を return してここで抜ける（説明済み）。
    if [start.0, start.1, end.0, end.1]
        .iter()
        .any(|v| v.abs() > MAX_COORD)
    {
        return Err(GradientError::OutOfRange);
    }
    // 組どうしの == は、項目ごとに比べる（x も y も同じなら true）。
    if start == end {
        return Err(GradientError::SamePoints);
    }

    // Ok(()) は、成功で、中身は () 。最後の式なので、; を付けずに返す。
    Ok(())
}

// 3×3 の行列の逆行列（余因子を行列式で割る）。行列式が 0 の行列は渡さない（OKLab の行列は、0 ではない）。
// const fn は、コンパイルのときにも呼べる関数（上の const FROM_OKLAB が使う）。中に書けるのは、計算・配列の番号・let のような、コンパイルのときに決められるものだけ（クロージャや map は書けない）。
// m は 3×3 の行列。m[1][2] のように番号を 2 つ付けると、1 つ目の番号の行の、2 つ目の番号の列（番号は 0 から）。
const fn invert(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    // c00・c01・c02 は、0 行目の余因子（2×2 の部分の「たすき掛けの差」）。変数名は数学の書き方に合わせた。
    let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
    let c01 = m[1][2] * m[2][0] - m[1][0] * m[2][2];
    let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
    // 行列式 det は、0 行目の要素と余因子を掛けて足した値。逆行列は、これで割って作る。
    let det = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;

    // ; が無い最後の式（3×3 の配列そのもの）が戻り値。余因子の行と列を入れ替えた並びを、det で割る。
    [
        [
            c00 / det,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) / det,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) / det,
        ],
        [
            c01 / det,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) / det,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) / det,
        ],
        [
            c02 / det,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) / det,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) / det,
        ],
    ]
}

// OKLab を線形 sRGB に戻す（linear_to_oklab の逆）。行列を掛けて LMS の立方根にし、3 乗して LMS に戻してから、もう一度行列を掛ける。
// [f64; 3] は f64 が 3 つの配列で、コピーして渡す。
pub(crate) fn oklab_to_linear(lab: [f64; 3]) -> [f64; 3] {
    // 配列の map（Stop::new で説明済み）。FROM_OKLAB の各行 row に、クロージャを当てて、3 つの値の配列 lms を作る。{ } のクロージャは、最後の式（root * root * root）が値。
    let lms = FROM_OKLAB.map(|row| {
        // dot は pick.rs の内積。今回、同じクレートの中に見せるため pub(crate) にした。
        let root = dot(row, lab);
        // root * root * root は 3 乗（立方根の逆）。
        root * root * root
    });

    // 同じ map。最後の式が戻り値で、線形 sRGB の 3 つの値。
    FROM_LMS.map(|row| dot(row, lms))
}

// 位置 t（0.0〜1.0）の色。stops は等間隔に並んでいる。ちょうど色の位置、端、隣と同じ色の間は、指定された色をそのまま返す（fill と同じバイトになるように）。
// LinearPaint は fill.rs の型の別名（線形の色と透明度の組）。戻り値の型に別名をそのまま使える。&[Stop] は並びを借りる。
fn color_at(stops: &[Stop], t: f64, table: &[f32; 256]) -> LinearPaint {
    // len() は usize。色は 2 つ以上あるので、1 を引いても 0 未満にならない（usize は負にならないので、0 - 1 はあふれる）。last は最後の番号。
    let last = stops.len() - 1;
    // as f64 は型の変換（説明済み）。as は * より先に効くので、t * (last as f64)。0.0〜last の範囲にのばす。
    let scaled = t * last as f64;
    // as usize は、小数部を捨てて番号にする（92 で説明済み）。min は小さいほう。t が 1.0 のときも、last を超えない。
    let index = (scaled as usize).min(last);
    // index 番目の色から、次の色へ、どれだけ進んだか（0.0 以上 1.0 未満）。
    let ratio = scaled - index as f64;
    // (a, b) で組を作り、すぐ (from, to) に分ける。&stops[番号] は、要素を借りる（コピーしない）。(index + 1).min(last) は、最後の色のときは自分自身にする。
    let (from, to) = (&stops[index], &stops[(index + 1).min(last)]);

    // || は「または」（説明済み）。配列どうしの == は、全部の要素が同じなら true。
    if ratio <= 0.0 || from.color == to.color {
        // return で途中で戻る。exact は下の関数。
        return exact(from.color, table);
    }

    // 最後の式が戻り値。
    mix(from, to, ratio)
}

// 指定された 8bit の色を、線形の色と透明度にする（fill と同じ変え方）。
fn exact(color: Rgba, table: &[f32; 256]) -> LinearPaint {
    // table[番号] で、線形の値を引く（usize::from は番号用に広げる。fill.rs で説明済み）。
    let paint = [
        table[usize::from(color[0])],
        table[usize::from(color[1])],
        table[usize::from(color[2])],
    ];

    // 組 (線形の色, 透明度) が戻り値（LinearPaint）。
    (paint, f64::from(color[3]) / 255.0)
}

// 2 つの色を、割合 ratio（0.0 より大きく 1.0 より小さい）で混ぜる。premultiplied の 4 つの値を線形に混ぜ、アルファで割って straight に戻す。アルファが 0 の所は、色も 0。
// &Stop は、Stop を借りる。
fn mix(from: &Stop, to: &Stop, ratio: f64) -> LinearPaint {
    // 型の注釈 [f64; 4] が、from_fn で作る配列の長さを決める。from_fn(|i| 式) は、番号 i（0〜3）から値を作って配列にする（color.rs で説明済み）。std::array は標準ライブラリのモジュール。
    let mixed: [f64; 4] = std::array::from_fn(|i| {
        // from.premultiplied[i] は、借りた Stop の項目の配列の i 番目。1.0 - ratio と ratio を重みにして足す（線形の補間）。最後の式がクロージャの値。
        from.premultiplied[i] * (1.0 - ratio) + to.premultiplied[i] * ratio
    });
    // mixed[3] は、混ぜたアルファ。clamp で 0.0〜1.0 に収める。
    let alpha = mixed[3].clamp(0.0, 1.0);
    // [0.0; 3] は、0.0 を 3 つ並べた配列（説明済み）。アルファが 0 なら割れないので、色も 0 の組を返す。
    if alpha <= 0.0 {
        return ([0.0; 3], 0.0);
    }
    // 3 つの値をアルファで割って straight（アルファを掛ける前）に戻してから、線形 sRGB にする。
    let linear = oklab_to_linear([mixed[0] / alpha, mixed[1] / alpha, mixed[2] / alpha]);

    // 配列の map で、各値を 0.0〜1.0 に収めて f32 にする（as f32 は説明済み）。(配列, alpha) の組が戻り値。
    (linear.map(|value| value.clamp(0.0, 1.0) as f32), alpha)
}

// cfg(test) は、テストのときだけ組み込む指示。mod tests { } は、そのまとまり（error.rs で説明済み）。
#[cfg(test)]
mod tests {
    // use super::{...} は、1 つ上（このファイルの本体）の名前をまとめて使う（説明済み）。private な Stop・color_at・oklab_to_linear も、中のモジュールからは使える。linear_to_oklab は、本体が use で取り込んだ名前を、super 経由で受ける。
    use super::{
        GradientError, Shape, Stop, check_gradient, color_at, gradient_image, linear_to_oklab,
        oklab_to_linear,
    };
    // ここから下の use は、同じ形。fill_image は fill.rs の単色の塗り、region_mask は多角形からマスクを作る関数。
    use crate::color::linear_table;
    use crate::fill::{Rgba, fill_image};
    use crate::image::Image;
    // MAX_COORD を足して取り込む（本体の use と同じ名前）。上限ちょうどと、上限を超える値を作るのに使う。
    use crate::region::{MAX_COORD, Mask, Point, region_mask};

    // const で名前をつけた色。Rgba は赤・緑・青・透明度の 4 バイトの配列。
    const RED: Rgba = [255, 0, 0, 255];
    const BLUE: Rgba = [0, 0, 255, 255];

    // 画素ごとに色と透明度が違う画像（fill のテストと同じ作り）。
    fn patterned(width: u32, height: u32) -> Image {
        // Vec::new() は空の Vec。mut は、あとで書き換える印。型は、下の extend_from_slice から Vec<u8> と決まる。
        let mut pixels = Vec::new();
        // 0..(width * height) は、0 から画素の数の手前まで（説明済み）。
        for index in 0..(width * height) {
            // % は割った余り。u8::try_from は、入りきらなければ Err で、unwrap_or(0) は、Err なら 0 にする。ここでは 251 未満なので起きない。
            let value = u8::try_from(index % 251).unwrap_or(0);
            // 配列のリテラルに [番号] を付けて、4 つの透明度から 1 つを選ぶ。usize::try_from は、番号用の整数にする。
            let alpha = [255, 128, 1, 0][usize::try_from(index % 4).unwrap_or(0)];
            // extend_from_slice は、並びの終わりに、別の並びの中身を足す（説明済み）。1 画素分の 4 バイト。
            pixels.extend_from_slice(&[value, 255 - value, 90, alpha]);
        }
        // Image::new は Result を返す。expect("文") は、Ok なら中身を取り出し、Err ならその文で止める（テストの中だけで使ってよい。test_jpeg.rs で説明済み）。
        Image::new(width, height, pixels).expect("作れる")
    }

    // 画素 (x, y) の 4 バイト。
    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        // as usize は、番号用の整数にする（説明済み）。1 画素は 4 バイトで、先頭のバイトの番号。
        let at = ((y * image.width() + x) * 4) as usize;
        // &配列[a..b] は、a から b の手前までを借りる（説明済み）。
        let bytes = &image.pixels()[at..at + 4];
        // 4 つのバイトを配列にして返す。
        [bytes[0], bytes[1], bytes[2], bytes[3]]
    }

    // 左上 (x0, y0)、右下 (x1, y1) の四角形のマスク。
    fn square(x0: f64, y0: f64, x1: f64, y1: f64, feather: f64, width: u32, height: u32) -> Mask {
        // vec![...] は、Vec を作るマクロ。(x, y) の組が Point。左の型 Vec<Point> は、読みやすくするために書いてある。
        let polygon: Vec<Point> = vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        // &polygon は、Vec<Point> を &[Point] として借りる。expect で、成功の Mask を取り出す。
        region_mask(&polygon, feather, width, height).expect("作れる")
    }

    // 画像の全部を覆うマスク。
    fn whole(width: u32, height: u32) -> Mask {
        // square を、画像の全体の大きさで呼ぶ。f64::from(width) は u32 を f64 に広げる。引数は 1 行に 1 つずつ並ぶ（rustfmt の形）。
        square(
            0.0,
            0.0,
            f64::from(width),
            f64::from(height),
            0.0,
            width,
            height,
        )
    }

    // 何も入っていない（透明な）画像。
    fn blank(width: u32, height: u32) -> Image {
        // vec![0; n] は、0 を n 個並べた Vec（説明済み）。全部 0 は、透明な黒。
        Image::new(width, height, vec![0; (width * height * 4) as usize]).expect("作れる")
    }

    // #[test] は、テストの関数の印（説明済み）。名前は日本語にする決まり。
    #[test]
    fn 両端の色が指定どおりになり手前と先は端の色になる() {
        let image = blank(10, 1);
        let mask = whole(10, 1);

        // 画素 2 の中心が start、画素 7 の中心が end。
        // &[RED, BLUE] は、2 つの色の配列を借りて、並び（&[Rgba]）として渡す。(2.5, 0.5) は Point の組。引数が多いので 1 行に 1 つずつ並ぶ。
        let painted = gradient_image(
            &image,
            &mask,
            &[RED, BLUE],
            Shape::Linear,
            (2.5, 0.5),
            (7.5, 0.5),
        )
        .expect("塗れる");

        // a..=b は、b を含む範囲（説明済み）。x は 0・1・2。
        for x in 0..=2 {
            // assert_eq!(左, 右, メッセージ) は、等しくなければ止める。メッセージの {x} は、変数の値が入る（説明済み）。配列どうしの == は、全部の要素が同じかを見る。
            assert_eq!(pixel(&painted, x, 0), RED, "x = {x}");
        }
        // 7..10 は 7 から 9 まで。
        for x in 7..10 {
            assert_eq!(pixel(&painted, x, 0), BLUE, "x = {x}");
        }
    }

    #[test]
    fn 全部同じ色なら_fill_と_8bit_まで同じ絵になる() {
        let image = patterned(30, 20);
        let mask = square(4.0, 3.0, 25.5, 16.5, 2.0, 30, 20);

        // for は、配列の要素を 1 つずつ取り出す（説明済み）。色（4 バイトの配列）を 3 つ並べた配列。色は Copy なので、下で何度使っても元の値が残る。
        for color in [[10, 200, 30, 255], [250, 10, 10, 200], [40, 90, 200, 128]] {
            // fill_image は、fill.rs の単色の塗り。gradient の結果と比べる見本になる。
            let expected = fill_image(&image, &mask, color).expect("塗れる");
            // enum の値の配列。Shape は Copy なので、gradient_image に値で渡しても、メッセージでも使える。
            for shape in [Shape::Linear, Shape::Radial] {
                let painted = gradient_image(
                    &image,
                    &mask,
                    // 同じ色を 3 つ並べた配列。
                    &[color, color, color],
                    shape,
                    (5.0, 4.0),
                    (20.0, 12.0),
                )
                .expect("塗れる");

                // Image どうしを == で比べる（PartialEq）。{color:?} は、変数 color をデバッグの形で埋める（説明済み）。
                assert_eq!(painted, expected, "{color:?} {shape:?}");
            }
        }
    }

    #[test]
    fn 中間の色は_oklab_の補間になる() {
        // 赤と青の OKLab は、(0.62795536, 0.22486306, 0.12584630) と (0.45201372, -0.03245698, -0.31152815)。真ん中は、その平均 (0.53998454, 0.09620304, -0.09284092)。
        // 線形 sRGB に戻した値（手計算）は (0.26373429, 0.08657168, 0.36282427)。sRGB の 8bit にすると (140, 83, 162)。
        // Stop の配列。private な Stop も、中のモジュールから使える。
        let stops = [Stop::new(RED), Stop::new(BLUE)];
        // color_at は組を返すので、(paint, alpha) に分ける（説明済み）。&stops は配列を &[Stop] として借りる。&linear_table() は、その場で作った表（[f32; 256]）を借りる。
        let (paint, alpha) = color_at(&stops, 0.5, &linear_table());
        // 数の中の _ は、桁を読みやすくする区切り（説明済み）。手計算の 3 つの値の配列。
        let expected = [0.263_734_29, 0.086_571_68, 0.362_824_27];

        // paint は [f32; 3]。iter() は借りて 1 つずつ（要素は &f32）。zip は、2 つの並びを組にする（説明済み）。配列 expected をそのまま渡せる。(value, want) は、組を 2 つの変数に分ける。
        for (value, want) in paint.iter().zip(expected) {
            // assert!(条件, メッセージ) は、条件が false なら止める。*value は借りた f32 の中身で、f64::from で f64 に広げる。abs() は絶対値。1e-6 は 10 の -6 乗（説明済み）。小数は ==（完全に同じ）ではなく、差が小さいことで比べる。
            assert!((f64::from(*value) - want).abs() < 1e-6, "{paint:?}");
        }
        // 同じ形。メッセージは省略できる。
        assert!((alpha - 1.0).abs() < 1e-12);

        // &blank(3, 1) は、その場で作った値を借りる。
        let painted = gradient_image(
            &blank(3, 1),
            &whole(3, 1),
            &[RED, BLUE],
            Shape::Linear,
            (0.5, 0.5),
            (2.5, 0.5),
        )
        .expect("塗れる");
        // 手計算の 8bit と、そのまま比べる。
        assert_eq!(pixel(&painted, 1, 0), [140, 83, 162, 255]);
    }

    #[test]
    fn 半透明と不透明の間の色は割って戻した色とアルファが手計算と合う() {
        // 赤（アルファ 128）と青（アルファ 255）の真ん中。OKLab にアルファを掛けた値を平均し、アルファ 0.75098039 で割る。
        // 割って戻した OKLab は (0.51081406, 0.05354032, -0.16535601)。線形 sRGB は (0.13086712, 0.07568795, 0.53924584)。
        let stops = [Stop::new([255, 0, 0, 128]), Stop::new(BLUE)];
        let (paint, alpha) = color_at(&stops, 0.5, &linear_table());
        let expected = [0.130_867_12, 0.075_687_95, 0.539_245_84];

        // 上と同じ形。
        for (value, want) in paint.iter().zip(expected) {
            assert!((f64::from(*value) - want).abs() < 1e-5, "{paint:?}");
        }
        assert!((alpha - 0.750_980_39).abs() < 1e-7, "{alpha}");
    }

    #[test]
    fn 三つ以上の色は等間隔に並ぶ() {
        // Rgba は別名なので、型の注釈に使える。
        let green: Rgba = [0, 255, 0, 255];
        let painted = gradient_image(
            &blank(5, 1),
            &whole(5, 1),
            &[RED, green, BLUE],
            Shape::Linear,
            (0.5, 0.5),
            (4.5, 0.5),
        )
        .expect("塗れる");

        // 両端と真ん中が、指定した色のとおりになる。
        assert_eq!(pixel(&painted, 0, 0), RED);
        assert_eq!(pixel(&painted, 2, 0), green);
        assert_eq!(pixel(&painted, 4, 0), BLUE);
    }

    #[test]
    fn 透明へ薄れる塗りでも間に別の色が出ない() {
        // 赤から、色の違う透明（黒・青）へ。どの画素も、色は赤のまま、透明度だけが下がる。
        // 色の違う透明を 2 つ並べた配列。
        for clear in [[0, 0, 0, 0], [0, 0, 255, 0]] {
            let painted = gradient_image(
                &blank(9, 1),
                &whole(9, 1),
                &[RED, clear],
                Shape::Linear,
                (0.5, 0.5),
                (8.5, 0.5),
            )
            .expect("塗れる");

            // mut は、あとで書き換える印。256 は u8 のどの値より大きいので、最初の画素も下の比べが通る。型は、下の i32::from(a) と比べるので i32 になる。
            let mut previous = 256;
            // 0..8 は 0 から 7 まで。端の 8 は、ループのあとで別に確かめる。
            for x in 0..8 {
                // 配列を 4 つの変数に分ける（説明済み）。
                let [r, g, b, a] = pixel(&painted, x, 0);
                // 変数から配列を作って比べる。
                assert_eq!([r, g, b], [255, 0, 0], "x = {x}");
                // i32::from(u8) は広げる変換。前の画素より、アルファが下がり続ける。
                assert!(i32::from(a) < previous, "x = {x}: {a} < {previous}");
                // previous = 値 は、let mut の変数を書き換える。
                previous = i32::from(a);
            }
            // 端の透明の画素は、何も塗られない。
            assert_eq!(pixel(&painted, 8, 0), [0, 0, 0, 0]);
        }
    }

    #[test]
    fn 円の中心は最初の色で外は最後の色になる() {
        // 中心 (4.5, 4.5)、半径 4。
        let painted = gradient_image(
            &blank(9, 9),
            &whole(9, 9),
            &[RED, BLUE],
            Shape::Radial,
            (4.5, 4.5),
            (8.5, 4.5),
        )
        .expect("塗れる");

        assert_eq!(pixel(&painted, 4, 4), RED);
        assert_eq!(pixel(&painted, 8, 4), BLUE);
        assert_eq!(pixel(&painted, 0, 0), BLUE);
        // 半径の半分（t = 0.5）は、linear の真ん中と同じ色。
        assert_eq!(pixel(&painted, 6, 4), [140, 83, 162, 255]);
        // 向きによらず、中心からの距離で決まる。
        assert_eq!(pixel(&painted, 4, 6), pixel(&painted, 6, 4));
    }

    #[test]
    fn start_と_end_が同じ点なら誤りになる() {
        // expect を付けず、Result のまま受け取る。
        let result = gradient_image(
            &blank(4, 4),
            &whole(4, 4),
            &[RED, BLUE],
            Shape::Linear,
            (1.5, 2.5),
            (1.5, 2.5),
        );

        // Err(形) と比べる。Result・GradientError・Image が PartialEq と Debug を持つので、assert_eq! で比べられる。
        assert_eq!(result, Err(GradientError::SamePoints));
    }

    #[test]
    fn start_か_end_が有限の数でなければ誤りになる() {
        // 組の配列を 1 つずつ取り出し、(start, end) の 2 つの Point に分ける（説明済み）。f64::NAN は「数でない値」、f64::INFINITY と f64::NEG_INFINITY は +∞ と -∞。どれも is_finite() が false。
        for (start, end) in [
            ((f64::NAN, 0.0), (3.0, 3.0)),
            ((0.0, 0.0), (3.0, f64::INFINITY)),
            ((0.0, f64::NEG_INFINITY), (3.0, 3.0)),
            ((f64::NAN, 0.0), (f64::NAN, 0.0)),
        ] {
            let result = gradient_image(
                &blank(4, 4),
                &whole(4, 4),
                &[RED, BLUE],
                Shape::Radial,
                start,
                end,
            );

            assert_eq!(result, Err(GradientError::NotFinite), "{start:?} {end:?}");
        }
    }

    #[test]
    fn 色の数が_2_から_16_の外なら誤りになる() {
        // 色の数の配列。
        for count in [0, 1, 17, 40] {
            // vec![値; 個数]（説明済み）。RED を count 個並べる。count は個数に使うので usize。
            let colors = vec![RED; count];
            let result = gradient_image(
                // &colors は、Vec<Rgba> を &[Rgba] として借りる。
                &blank(4, 4),
                &whole(4, 4),
                &colors,
                Shape::Linear,
                (0.0, 0.0),
                (3.0, 3.0),
            );

            assert_eq!(result, Err(GradientError::BadColorCount), "{count} 色");
        }
        for count in [2, 16] {
            let colors = vec![RED; count];
            // assert!(式, メッセージ) の式が複数行の形。is_ok() は、Ok なら true。
            assert!(
                gradient_image(
                    &blank(4, 4),
                    &whole(4, 4),
                    &colors,
                    Shape::Linear,
                    (0.0, 0.0),
                    (3.0, 3.0),
                )
                .is_ok(),
                "{count} 色"
            );
        }
    }

    #[test]
    fn 範囲の外とマスクが0の画素は元のバイトのまま() {
        let image = patterned(40, 30);
        let mask = square(10.0, 8.0, 22.5, 19.5, 2.0, 40, 30);
        // bounds() は Option（値を持つ窓。無ければ None）。expect で取り出す（説明済み）。
        let bounds = mask.bounds().expect("範囲がある");

        let painted = gradient_image(
            &image,
            &mask,
            &[RED, [0, 255, 0, 128], BLUE],
            Shape::Linear,
            (10.5, 8.5),
            (22.5, 19.5),
        )
        .expect("塗れる");

        // 塗られた画素を数える変数。mut は書き換える印。
        let mut changed = 0;
        for y in 0..30 {
            for x in 0..40 {
                // && は「かつ」。比べた結果の bool を、変数 inside に入れる。bounds は、マスクが値を持つ窓。
                let inside = x >= bounds.x
                    && x < bounds.x + bounds.width
                    && y >= bounds.y
                    && y < bounds.y + bounds.height;
                // ! は「でない」、|| は「または」。窓の外か、マスクが 0 の画素は、元のバイトのまま。
                if !inside || mask.get(x, y) == 0.0 {
                    assert_eq!(pixel(&painted, x, y), pixel(&image, x, y), "({x}, {y})");
                // else if は、前の条件が false で、この条件が true のとき。!= は「等しくない」。
                } else if pixel(&painted, x, y) != pixel(&image, x, y) {
                    // += は、足して代入する。
                    changed += 1;
                }
            }
        }
        assert!(changed > 100, "範囲の中は塗られている: {changed}");
    }

    #[test]
    fn oklab_と線形の往復が_1e_6_以内で元に戻る() {
        // f64 の配列。f64 は Copy なので、下の for に何度渡しても使える。
        let steps = [0.0, 0.05, 0.2, 0.5, 0.8, 0.95, 1.0];
        // 3 重の for（説明済み）で、赤・緑・青の組み合わせを全部試す。
        for r in steps {
            for g in steps {
                for b in steps {
                    // 線形 → OKLab → 線形。内側の呼び出しから先に動く。
                    let back = oklab_to_linear(linear_to_oklab([r, g, b]));

                    // back は [f64; 3]。iter() の要素は &f64。
                    for (got, want) in back.iter().zip([r, g, b]) {
                        // got は借りた f64（&f64）。&f64 - f64 は、そのまま引き算できる。
                        assert!((got - want).abs() < 1e-6, "{back:?} {r} {g} {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn start_と_end_の座標が上限ちょうどなら通り上限を超えると誤りになる() {
        // RED と BLUE は、上の const の色（4 バイトの配列）。2 色を並べた配列で、色の数の下限 2 を満たす。
        let colors = [RED, BLUE];
        // 長い名前 MAX_COORD を、短い変数 max に入れる（f64 のコピー）。
        let max = MAX_COORD;

        // 上限ちょうど（負も）は通る。
        // &colors は、配列を借りて渡す（引数は &[Rgba]）。(-max, max) は、x が負の上限、y が正の上限の点（- は前に付けると符号を反転）。Ok(()) は、値の無い成功（説明済み）。
        assert_eq!(check_gradient(&colors, (-max, max), (max, -max)), Ok(()));
        // start と end の x と y、それぞれが上限を超えたら、OutOfRange。
        // for (start, end) in [ ... ] は、組の配列を 1 つずつ取り出し、組を start と end の 2 つの変数に分ける（view.rs のテストで説明済み）。4 つの組は、start の x・start の y・end の x・end の y のそれぞれが、上限を 1 だけ超える場合。
        for (start, end) in [
            ((max + 1.0, 0.0), (0.0, 1.0)),
            ((0.0, -max - 1.0), (0.0, 1.0)),
            ((0.0, 0.0), (max + 1.0, 1.0)),
            ((0.0, 0.0), (1.0, -max - 1.0)),
        ] {
            assert_eq!(
                // assert_eq! の 3 つ目の引数 "{start:?} {end:?}" は、落ちたときに出す文。{start:?} は、変数を Debug の形で埋める（説明済み）。どの組で落ちたか分かる。
                check_gradient(&colors, start, end),
                Err(GradientError::OutOfRange),
                "{start:?} {end:?}"
            );
        }
    }
}
