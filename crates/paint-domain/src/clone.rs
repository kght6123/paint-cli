// paint clone の計算（DESIGN §4・§5 の「3. paint clone」）。絵の source の点が dest の点に重なるように、絵の別の場所を回したり裏返したりして、範囲の窓に重ねる。ここは計算だけ。
// 重ね方は patch と同じ（fill.rs の composite_linear）。強さ = マスクの値 × 元の画素の透明度。元の位置は、重ねる前の絵から読む。

// use 道::{A, B}; は、同じ場所から複数の名前を取り込む（gradient.rs で説明済み）。次の 2 行の use も同じ形。LinearPaint は、(線形の赤・緑・青, 透明度) の組の別名。composite_linear は、画素ごとに「重ねる色（あれば）」を返す関数を渡して、画像に重ねる関数（どちらも fill.rs）。Mask と Bounds は region.rs の型で、被覆率マスクと、値のある画素の範囲。
use crate::fill::{LinearPaint, composite_linear};
use crate::image::{Image, ImageError};
// MAX_COORD は、region.rs の座標の上限（f64。gradient.rs でも使っている）。
use crate::region::{Bounds, MAX_COORD, Mask};

// 回転は 90 度の倍数かを見る許し幅（90 で割った値の差）。これ以内なら、sin と cos を正確な 0・1・−1 にする。
// const は変わらない値（説明済み）。1e-12 は 10 の -12 乗（説明済み）。下の 3 つの const も同じ形で、型はどれも f64。-0.5 のように、負の数は前に - を付けて書く。
const QUARTER_TOLERANCE: f64 = 1e-12;
// 元の位置が画素の中心に重なったとみなす許し幅（画素）。
const HIT_TOLERANCE: f64 = 1e-9;
// 双三次（Catmull-Rom 型）の係数 a。
const CUBIC_A: f64 = -0.5;
// rotate の絶対値の上限（度）。
const MAX_ROTATE: f64 = 360.0;

// 写すときの裏返し。Horizontal は左右、Vertical は上下を入れ替える。回すより先に行う。
// derive の中身は説明済み（Clone・Copy は fill.rs、Debug・Eq・PartialEq は gradient.rs）。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
// 値を持たない 3 つの形だけの enum（説明済み）。形の名前は、Flip::Horizontal のように、型の名前 :: 形の名前 で書く。
pub enum Flip {
    Horizontal,
    None,
    Vertical,
}

// clone を作れなかった理由。NotFinite・RotateOutOfRange・NoOverlap は頼み方の誤り（入力の誤り）、Image は、できた画像を作れなかった内部の誤り。
// 上の derive から Clone と Copy を除いたもの（gradient.rs の GradientError と同じ）。
#[derive(Debug, Eq, PartialEq)]
// Image(ImageError) は、ImageError を 1 つ包んで持つ形（gradient.rs で説明済み）。ほかは値を持たない形。形の上の // は、その形の説明。
pub enum CloneError {
    Image(ImageError),
    // 範囲を元の側に移した四角が、画像と 1 画素も重ならない。
    NoOverlap,
    // source・dest・rotate のどれかが、NaN か無限大。
    NotFinite,
    // source か dest の座標の絶対値が、MAX_COORD を超える。
    OutOfRange,
    // rotate が −360〜360 の外。
    RotateOutOfRange,
}

// 貼る先の座標から元の座標へ戻す変換。source を dest に重ね、flip → rotate の順に写す（戻すときは逆順）。
// Debug・Eq・PartialEq は付けない（このファイルでは使わない）。Copy を付けられるのは、中の f64 と f64 の組と Flip が、全部 Copy だから。Copy があるので、transform を何度関数に渡しても、元の変数が使える。
#[derive(Clone, Copy)]
// pub の無い struct は、このファイルの中だけで使える（gradient.rs で説明済み）。cos: f64 は「項目の名前: 型」。dest と source は (f64, f64) の組で、x と y。
struct Transform {
    cos: f64,
    dest: (f64, f64),
    flip: Flip,
    sin: f64,
    source: (f64, f64),
}

/// 絵の source の点が dest の点に重なるように、絵の別の場所を回したり裏返したりして、範囲に重ねる。回転と反転の中心も、この点。先に裏返し、次に回す。
/// `rotate_degrees` は、画面で見て時計回りが正の度数（−360〜360）。画素の中心から元の位置を逆算し、画素の中心に 1e-9 以内で重なればその色をそのまま、重ならなければ、まわり 4×4 画素の双三次（a = −0.5、リニア・premultiplied）で混ぜ、読んだ 4×4 画素の最小〜最大（R・G・B・A ごと）に収める。
/// 元の位置が画像の外の画素は塗らない。マスクが 0 の画素はバイトのまま。回転も反転もなく source と dest が同じなら、画像をそのまま返す。
/// # Errors
/// `check_clone` の誤りのとき（有限でない、rotate が範囲の外、範囲を元の側に移した四角が画像と重ならない）、画像を作れないとき。
// fn の引数は 1 行に 1 つ並べた形（引数が長いと、rustfmt がこの形にする）。&Image と &Mask は借りる（読むだけ。説明済み）。(f64, f64) は、x と y の組。-> Result<Image, CloneError> は、成功なら新しい Image、失敗なら CloneError。
pub fn clone_image(
    image: &Image,
    mask: &Mask,
    source: (f64, f64),
    dest: (f64, f64),
    rotate_degrees: f64,
    flip: Flip,
) -> Result<Image, CloneError> {
    // transform_of は下にある関数。貼る先の座標から元の座標へ戻す変換（Transform）を作る。
    let transform = transform_of(source, dest, rotate_degrees, flip);
    // (a, b) は組（タプル）を作る。size.0 が幅、size.1 が高さ（どちらも u32）。
    let size = (image.width(), image.height());

    // 入力と、範囲を元の側に移した四角を確かめる（dry-run と同じ確かめ）。
    // ? は、Err ならここで関数を抜ける（説明済み）。成功の Ok(()) は中身が無いので、受け取らずに次へ進む。mask.bounds() は、値のある画素の範囲 Option<Bounds>（region.rs）。
    check_clone(mask.bounds(), size, source, dest, rotate_degrees, flip)?;
    // 動かさない写しは、重ねると半透明の画素の透明度が上がるので、複製を返す（patch_self の offset (0, 0) と同じ）。
    // if は、条件が true のときだけ中を実行する（patch.rs で説明済み）。transform は Copy なので、ここで渡したあとも、下でまた使える。
    if is_identity(transform) {
        // return は、関数をここで終える（説明済み）。image は借りた &Image なので、clone() で複製して、持ち主のある Image にして返す（patch.rs で説明済み）。
        return Ok(image.clone());
    }

    // |x, y, table| { ... } は 3 つの引数を取るクロージャ（fill.rs で説明済み）。外の image と transform を借りて使える。composite_linear が画素ごとに呼び、重ねる色 Option<LinearPaint> を返してもらう。最後の .map_err(CloneError::Image) は、Err の中身だけを ImageError から CloneError::Image(..) に包む（説明済み）。式全体に ; が無いので、これが関数の戻り値。
    composite_linear(image, mask, |x, y, table| {
        // 最後の式（; なし）が、クロージャの値。f64::from(x) は u32 を f64 に広げる（説明済み）。+ 0.5 は、画素の左上の角から画素の中心にする。引数が長いので、rustfmt が 1 行に 1 つ並べた形。
        sample(
            image,
            table,
            map_point(transform, f64::from(x) + 0.5, f64::from(y) + 0.5),
        )
    })
    .map_err(CloneError::Image)
}

/// 入力が正しく、範囲 window を元の側に移した四角が、大きさ size（幅, 高さ）の画像と 1 画素でも重なるかを確かめる。画像は作らない。window が None（値のある画素が無い）なら、入力だけ確かめる。
/// 移した四角は、四隅を移して外接する長方形で見る（回すと、実際より広めに重なると答えることがある）。
/// # Errors
/// source・dest・rotate が有限でない（NotFinite）、source・dest の座標の絶対値が MAX_COORD を超える（OutOfRange）、rotate が −360〜360 の外（RotateOutOfRange）、重ならない（NoOverlap）。
// window: Option<Bounds> は、範囲があるか（Some）無いか（None）（diff.rs で説明済み）。size: (u32, u32) は、幅と高さの組。Result<(), CloneError> の () は、中身の無い値で、成功は Ok(()) と書く（rust-guide の 97 で説明済み）。
pub fn check_clone(
    window: Option<Bounds>,
    size: (u32, u32),
    source: (f64, f64),
    dest: (f64, f64),
    rotate_degrees: f64,
    flip: Flip,
) -> Result<(), CloneError> {
    // source.0 は組の 1 つ目（x）、source.1 は 2 つ目（y）。5 つの値の配列を作り、iter().all(|v| 条件) で、全部が有限かを見る（gradient.rs で説明済み）。
    let finite = [source.0, source.1, dest.0, dest.1, rotate_degrees]
        .iter()
        .all(|value| value.is_finite());
    // ! は「でない」（説明済み）。有限でなければ、失敗の値 Err(..) を return して、関数をここで終える。
    if !finite {
        return Err(CloneError::NotFinite);
    }
    // 座標の絶対値が MAX_COORD（region add と同じ上限）を超えたら断る。rotate は対象外。
    // any(|value| 条件) は、1 つでも条件が true なら true（curve.rs で説明済み）。4 つの座標を借りて 1 つずつ見て、abs() の絶対値が上限を超えたものが 1 つでもあれば入る。gradient.rs の check_gradient と同じ形。
    // 超えたら、Err(..) を return して、ここで関数を終える（説明済み）。rotate は配列に入れていないので、この上限は掛からない。
    if [source.0, source.1, dest.0, dest.1]
        .iter()
        .any(|value| value.abs() > MAX_COORD)
    {
        return Err(CloneError::OutOfRange);
    }
    // abs() は絶対値。-360〜360 の外かを、1 回の比べで見る。
    if rotate_degrees.abs() > MAX_ROTATE {
        return Err(CloneError::RotateOutOfRange);
    }
    // 窓が無ければ、貼る先が無いので、重なりは見ない。
    // let Some(x) = 値 else { ... }; は、値が Some のときだけ中身を取り出す（region.rs で説明済み）。None なら else の中で、関数を Ok(()) で抜ける。同じ名前 window で隠す（説明済み）。
    let Some(window) = window else {
        return Ok(());
    };

    let transform = transform_of(source, dest, rotate_degrees, flip);
    // window.x は、Bounds の項目（u32）。f64::from で小数にする。top・right・bottom も同じ形。
    let left = f64::from(window.x);
    let top = f64::from(window.y);
    let right = left + f64::from(window.width);
    let bottom = top + f64::from(window.height);
    // 四隅を元の側へ移し、外接する長方形を作る。
    // 配列の map は、各要素に関数を当てて、同じ長さの新しい配列にする（gradient.rs で説明済み）。|(x, y)| は、引数の組をその場で 2 つの変数に分けて受け取るクロージャ（stroke.rs で説明済み）。mapped は、元の側へ移した 4 つの点の配列。
    let mapped = [(left, top), (right, top), (left, bottom), (right, bottom)]
        .map(|(x, y)| map_point(transform, x, y));
    // クロージャの引数に、型を書いた形。pick: fn(&(f64, f64)) -> f64 は、「点を借りて f64 を返す関数」の型（region.rs で説明済み）。呼ぶときは、外の変数を使わないクロージャ（|p| p.0 など）を、そのまま渡せる。mapped.iter().map(pick) で全部の点から値を取り出し、fold(f64::INFINITY, f64::min) で最小を取る（region.rs で説明済み）。mapped は借りて使うので、lowest と highest の両方から使える。
    let lowest =
        |pick: fn(&(f64, f64)) -> f64| mapped.iter().map(pick).fold(f64::INFINITY, f64::min);
    // lowest と同じ形。f64::NEG_INFINITY（-∞。gradient.rs で説明済み）から始めて、f64::max で最大を取る。
    let highest =
        |pick: fn(&(f64, f64)) -> f64| mapped.iter().map(pick).fold(f64::NEG_INFINITY, f64::max);
    // 半開区間 [0, 幅) と、1 画素でも重なるか。
    // |p| p.0 は、点 p の x を返すクロージャ（region.rs で説明済み）。&& は「かつ」。x の最大が 0 より大きく、最小が幅より小さければ、横に重なる。
    let across = highest(|p| p.0) > 0.0 && lowest(|p| p.0) < f64::from(size.0);
    // |p| p.1 は、点 p の y を返す。同じ形で、縦に重なるかを見る。
    let down = highest(|p| p.1) > 0.0 && lowest(|p| p.1) < f64::from(size.1);
    // !( 条件 ) は、かっこの中全体の反転。横と縦の両方に重なるときだけ、if に入らず先へ進む。
    if !(across && down) {
        return Err(CloneError::NoOverlap);
    }

    // 最後の式（; なし）が戻り値。Ok(()) は、成功で中身が無い。
    Ok(())
}

// 双三次の重み（Catmull-Rom 型）。d は、補間する位置から画素の中心までの距離（0〜2）。
// 引数も戻り値も f64 の関数。
fn kernel(d: f64) -> f64 {
    // if ... else は値を返す式（orient.rs で説明済み）。{ } の最後の式（; なし）が値になり、関数の戻り値になる。d が 1 以下か、1 より大きいか（2 まで）で、式を分ける。
    if d <= 1.0 {
        // d * d * d は d の 3 乗。式は (a + 2)d³ − (a + 3)d² + 1。
        (CUBIC_A + 2.0) * d * d * d - (CUBIC_A + 3.0) * d * d + 1.0
    } else {
        // 式は a d³ − 5a d² + 8a d − 4a。
        CUBIC_A * d * d * d - 5.0 * CUBIC_A * d * d + 8.0 * CUBIC_A * d - 4.0 * CUBIC_A
    }
}

// 4 画素分の重み。t は、2 番目の画素の中心から補間する位置までの距離（0 以上 1 未満）。合計は 1。
// 戻り値の [f64; 4] は、f64 が 4 つの配列（説明済み）。[a, b, c, d] で、4 つの値の配列を作る。補間する位置からの距離は、前の 2 画素が 1 + t と t、後ろの 2 画素が 1 − t と 2 − t。
fn weights(t: f64) -> [f64; 4] {
    [kernel(1.0 + t), kernel(t), kernel(1.0 - t), kernel(2.0 - t)]
}

// 画像の画素 (x, y) の 4 バイト。番号が画像の外なら、いちばん近い縁の画素（補間の 4×4 が縁にかかるときだけ）。
// -> &[u8] は、画像の中の 4 バイトを借りたまま返す型（スライス）。借りる元の引数は image だけなので、戻り値の借りは image と同じ長さだけ生きる（ライフタイムは省略できる）。x と y は i64（符号つきの整数）で、負の番号も受け取れる。
fn pixel_at(image: &Image, x: i64, y: i64) -> &[u8] {
    // clamp(下限, 上限) で、番号を 0〜幅−1 に収める（説明済み）。i64::from(u32) は広げる変換。usize::try_from(i64) は入りきらなければ Err で、unwrap_or(0) で 0 にする（gradient.rs で説明済み。clamp したあとなので起きない）。col は列。
    let col = usize::try_from(x.clamp(0, i64::from(image.width()) - 1)).unwrap_or(0);
    // col と同じ形。row は行。
    let row = usize::try_from(y.clamp(0, i64::from(image.height()) - 1)).unwrap_or(0);
    // as usize は型の変換（説明済み）。as は * より強く結びつくので、image.width() as usize が先に usize になる。1 画素は 4 バイトなので、* 4 で、画素の全バイトの並びの中の番号になる。
    let at = (row * image.width() as usize + col) * 4;

    // pixels() は、全部のバイトを借りたスライス。[a..b] で一部を借りる（diff.rs で説明済み。b は含まない）。最後の式なので、これが戻り値。
    &image.pixels()[at..at + 4]
}

// 4 バイトの画素を、線形・premultiplied の 4 値にする。
// pixel: &[u8] は u8 の並びを借りる。table: &[f32; 256] は、長さ 256 の配列を借りる型（fill.rs で説明済み。8bit の値から、線形の値を引く表）。
fn premultiplied(pixel: &[u8], table: &[f32; 256]) -> [f64; 4] {
    // pixel[3] は 4 バイト目（透明度）。255 で割って 0.0〜1.0 にする（説明済み）。
    let alpha = f64::from(pixel[3]) / 255.0;
    // 引数の型 u8 を書いたクロージャ。外の alpha と table を借りて使える。usize::from(u8) は、広げる変換で、表の番号にする。table[番号] で線形の値（f32）を引き、f64::from で f64 にして、透明度を掛ける（premultiplied）。
    let linear = |channel: u8| alpha * f64::from(table[usize::from(channel)]);

    // 4 つの値の配列を作って返す。赤・緑・青は、透明度を掛けた値。4 つ目は、透明度そのもの。
    [linear(pixel[0]), linear(pixel[1]), linear(pixel[2]), alpha]
}

// 位置 (fx, fy)（画素の中心が整数）のまわり 4×4 画素を、双三次で混ぜた、線形・premultiplied の 4 値。結果は、読んだ 16 画素の最小〜最大（R・G・B・A ごと）に収める。
// at: (f64, f64) は、補間する位置の x と y の組。戻り値は、f64 が 4 つの配列。
fn interpolate(image: &Image, table: &[f32; 256], at: (f64, f64)) -> [f64; 4] {
    // let (a, b) = (..., ...); は、組を作って、すぐ 2 つの変数に分ける（region.rs で説明済み）。floor で切り下げ（説明済み）。ix と iy は、位置の左上の画素の番号（まだ f64）。
    let (ix, iy) = (at.0.floor(), at.1.floor());
    // at.0 - ix は、小数部（0 以上 1 未満）。weights は 4 つの重みの配列。wx は横の重み、wy は縦の重み。
    let (wx, wy) = (weights(at.0 - ix), weights(at.1 - iy));

    // (0..16) は 0 から 15 の範囲。fold(初めの値, |積み上げ, 要素| ...) は、要素を順に見て、積み上げた値を次へ渡す（diff.rs で説明済み）。ここでは 16 画素を順に見て、重みつきの和と、4 値ごとの最小・最大を積み上げる。積み上げは 3 つの配列の組で、最小は +∞、最大は -∞ から始める。
    // let (a, b, c) = 式; は、3 つの値の組を 3 つの変数に分ける（2 つの組は説明済み）。fold の引数が長いので、rustfmt が 1 行に 1 つずつ並べた形。
    let (sum, low, high) = (0..16).fold(
        // fold の初めの値。3 つの配列を並べた組で、和・最小・最大の順。[値; 4] は、同じ値を 4 つ並べた配列（説明済み）。f64::INFINITY は +∞、f64::NEG_INFINITY は -∞ を表す f64 の定数（gradient.rs で説明済み）。
        ([0.0_f64; 4], [f64::INFINITY; 4], [f64::NEG_INFINITY; 4]),
        // |(sum, low, high), n| { ... } は、引数が 2 つのクロージャ。1 つ目の引数は積み上げの組で、引数の場所でそのまま 3 つの変数に分けて受け取る（組を分けるパターンは、for の変数の場所で説明済み）。この sum・low・high は、クロージャの中だけの変数。上の let の sum・low・high は、この式が終わってから作られるので、別のもの。
        |(sum, low, high), n| {
            // % は余り、/ は整数どうしの割り算（小数部は捨てる）。n を、列 i（0〜3）と行 j（0〜3）にする。i と j は、下で配列の番号に使うので usize になる。
            let (i, j) = (n % 4, n / 4);
            // as i64 は、整数を符号つきの整数にする型の変換（説明済み）。ix は f64 なので、小数部を捨てて整数になる。補間の 4×4 は、位置の 1 つ前から 2 つ後ろまでなので、- 1 で 1 つ前にずらす。i と j は usize で負になれないので、先に as i64 にしてから引く。as は + や - より先に計算される。縁からはみ出す番号は、pixel_at が縁の画素にする。最小・最大にも、その画素が入る。
            let pixel = pixel_at(image, ix as i64 + i as i64 - 1, iy as i64 + j as i64 - 1);
            // 横の重みと縦の重みを掛けると、その画素の重みになる。
            let weight = wx[i] * wy[j];
            // 画素を、線形・premultiplied の 4 値にする（上の関数）。
            let color = premultiplied(pixel, table);

            // 3 つの配列の組が、クロージャの値（fold の次の積み上げ）。和、最小、最大の順。
            // ( , , ) は、3 つの値を並べて組にする書き方。
            (
                // [0, 1, 2, 3].map(|c| 式) は、番号 c ごとに式を計算して、4 つの配列にする（gradient.rs で説明済み）。c は配列の番号なので usize。sum[c] + weight * color[c] は、積み上げた和の c 番目に、重み × 色の c 番目を足す（* が先）。
                [0, 1, 2, 3].map(|c| sum[c] + weight * color[c]),
                // a.min(b) は、f64 の 2 つの値の小さいほう（fill.rs の min と同じ。整数にもある）。いまの最小と、この画素の値の小さいほうを、次の最小にする。
                [0, 1, 2, 3].map(|c| low[c].min(color[c])),
                // max は、min の反対で、大きいほう。
                [0, 1, 2, 3].map(|c| high[c].max(color[c])),
            )
        },
    );

    // 和を、読んだ 16 画素の最小〜最大に収める。a = −0.5 の双三次は、くっきりした境目で行きすぎるため。
    // sum[c].clamp(low[c], high[c]) は、sum[c] を low[c] 以上 high[c] 以下に収める（clamp は説明済み。ここは下限と上限が配列の c 番目）。; が無い最後の式なので、4 つの配列が、この関数の戻り値。
    [0, 1, 2, 3].map(|c| sum[c].clamp(low[c], high[c]))
}

// 元の位置 (u, v)（画像の座標。画素の中心は x + 0.5）で重ねる色。画像の外なら None。
// Option<LinearPaint> は、重ねる色があれば Some、無ければ None。LinearPaint は、(線形の赤・緑・青, 透明度) の別名（fill.rs）。
fn sample(image: &Image, table: &[f32; 256], at: (f64, f64)) -> Option<LinearPaint> {
    // 組 at を、その場で 2 つの変数に分ける（let (a, b) = 組; は説明済み）。
    let (u, v) = at;
    // NaN も「中に無い」になるように、contains で見る。
    // a..b は、a 以上 b 未満の範囲（半開区間）。contains(&値) で、入るか見る（説明済み）。f64 の範囲でも使える。NaN は、どの比べにも当てはまらず、contains が false になる。! で反転するので、NaN のときも if に入る。|| は「または」。
    if !(0.0..f64::from(image.width())).contains(&u)
        || !(0.0..f64::from(image.height())).contains(&v)
    {
        // return は、関数をここで終える。None は「重ねる色が無い」。
        return None;
    }
    // 画素の中心を原点にした位置。整数のとき、画素の中心にぴったり重なる。
    // 画素の中心が整数になるように、0.5 を引く（画素 x の中心は x + 0.5）。
    let (fx, fy) = (u - 0.5, v - 0.5);
    // round() は四捨五入（color.rs で説明済み）。いちばん近い整数。
    let (nx, ny) = (fx.round(), fy.round());
    // abs() は絶対値。<= は以下。&& は「かつ」。x も y も、整数との差が許し幅以内なら、中に入る。
    if (fx - nx).abs() <= HIT_TOLERANCE && (fy - ny).abs() <= HIT_TOLERANCE {
        // 画素の色をそのまま使う（composite が 8bit の色を重ねるときと同じ値）。
        // nx は f64。as i64 で整数にして、画素の番号にする。
        let pixel = pixel_at(image, nx as i64, ny as i64);
        // [0, 1, 2].map(クロージャ) は、赤・緑・青の番号から値を作って、3 つの配列にする（gradient.rs で説明済み）。pixel[index] は u8 の色。usize::from で表の番号にして、線形の値（f32）を引く。index は、pixel の番号に使うので usize になる。
        let paint = [0, 1, 2].map(|index| table[usize::from(pixel[index])]);
        // Some((a, b)) は、組を 1 つ包んだ Some（外側が Some、内側が組）。組は LinearPaint の形で、（線形の赤・緑・青の配列, 透明度）。
        return Some((paint, f64::from(pixel[3]) / 255.0));
    }

    // ここまでで、画素の中心にぴったり重ならなかったので、まわり 4×4 画素を混ぜる。
    let sum = interpolate(image, table, (fx, fy));
    // 収めてから straight に戻す（view の拡大・縮小と同じ）。透明なら、重ねるものが無い。
    // sum[3] は、混ぜた透明度。clamp で 0.0〜1.0 に収める（説明済み）。
    let alpha = sum[3].clamp(0.0, 1.0);
    // 透明なら、重ねる色が無いので None。
    if alpha <= 0.0 {
        return None;
    }
    // クロージャ。透明度で割って、premultiplied を元の色（straight）に戻し、0.0〜1.0 に収める。as f32 は f64 を f32 にする型の変換（説明済み）。外の alpha を借りて使える。
    let straight = |value: f64| (value / alpha).clamp(0.0, 1.0) as f32;

    // 最後の式。上の Some((a, b)) と同じ形で、組（赤・緑・青の配列, 透明度）を包む。配列の 3 つは、straight で戻した値。
    Some((
        [straight(sum[0]), straight(sum[1]), straight(sum[2])],
        alpha,
    ))
}

// 貼る先の座標 (x, y)（画像の座標。画素の中心は x + 0.5）から、元の座標を求める。dest を原点に逆回転・逆反転して、source に足す。
// t: Transform は値で受け取る（Copy なので、呼ぶ側の変数は、渡したあとも使える）。戻り値は、元の x と y の組。
fn map_point(t: Transform, x: f64, y: f64) -> (f64, f64) {
    // t.dest.0 は、項目 dest（組）の 1 つ目（x）。.0 や .1 は、続けて書ける（gradient.rs で説明済み）。
    let (dx, dy) = (x - t.dest.0, y - t.dest.1);
    // 回転（時計回りが正）を戻す。
    // 逆向きの回転の式。x' = cos × dx + sin × dy、y' = cos × dy − sin × dx。組を作って、すぐ 2 つの変数に分ける（説明済み）。
    let (rx, ry) = (t.cos * dx + t.sin * dy, t.cos * dy - t.sin * dx);
    // 反転を戻す。
    // match は値になる式（説明済み）。選ばれた腕の値（組）が、(fx, fy) に分けて入る。Flip の 3 つの形を全部書く。
    let (fx, fy) = match t.flip {
        // -rx は、rx の符号を反転した値（前に - を付ける）。水平は、x の向きだけを逆にする。
        Flip::Horizontal => (-rx, ry),
        // ここの None は Flip の形（Option の None ではない）。反転なしなので、そのまま。
        Flip::None => (rx, ry),
        // 垂直は、y の向きだけを逆にする。
        Flip::Vertical => (rx, -ry),
    };

    // 最後の式（; なし）が、戻り値の組。source に足して、元の位置にする。
    (t.source.0 + fx, t.source.1 + fy)
}

// 回転も反転もなく、source と dest が同じか。
// -> bool は、true か false を返す型。
fn is_identity(t: Transform) -> bool {
    // == は等しいか。enum の == は、derive の PartialEq があるので使える。小数の == は、sin_cos が 90 度の倍数に正確な 0・1・−1 を返すので、ここでは使ってよい。組どうしの == は、2 つの値がどちらも等しいときだけ true。最後の式なので、これが戻り値。
    t.flip == Flip::None && t.sin == 0.0 && t.cos == 1.0 && t.source == t.dest
}

// 度から (sin, cos) を求める。90 度の倍数は、正確な 0・1・−1 にする。
// 戻り値の (f64, f64) は、(sin, cos) の組。
fn sin_cos(degrees: f64) -> (f64, f64) {
    // 90 度の何個分か。
    let quarters = degrees / 90.0;
    // 四捨五入して、いちばん近い整数の個数にする。
    let turns = quarters.round();
    // 個数が整数からずれていれば（90 度の倍数でなければ）入る。
    if (quarters - turns).abs() > QUARTER_TOLERANCE {
        // std::f64::consts::PI は、円周率の定数（stroke.rs で説明済み）。度をラジアンにする。
        let radians = degrees * std::f64::consts::PI / 180.0;
        // libm::sin と libm::cos は、環境によらず同じ結果を返す（libm は color.rs で説明済み）。(a, b) は組で、return で関数をここで終える。
        return (libm::sin(radians), libm::cos(radians));
    }

    // (turns as i64) は、小数を整数にする型の変換。かっこで囲むと、そのあとに .メソッド を続けられる。rem_euclid(4) は、4 で割った余り（0〜3）で、負の数でも 0 以上になる（% だと、-1 % 4 は -1。-90 度は -1 個分なので、rem_euclid だと 3）。match の腕は、整数の値（1・2・3）と、_（それ以外の全部）を書く（_ は説明済み）。
    match (turns as i64).rem_euclid(4) {
        // 腕は「値 => 式」。90 度（1）は sin = 1、cos = 0。180 度（2）は sin = 0、cos = −1。270 度（3）は sin = −1、cos = 0。
        1 => (1.0, 0.0),
        2 => (0.0, -1.0),
        3 => (-1.0, 0.0),
        // 余りが 0 のとき（0 度）。sin = 0、cos = 1。_ は、上のどれでもない値の全部で、match は全部の値を書かないとコンパイルできないので、必要。
        _ => (0.0, 1.0),
    }
}

// 度から sin と cos を求めて、Transform の値にする。
fn transform_of(source: (f64, f64), dest: (f64, f64), degrees: f64, flip: Flip) -> Transform {
    // 戻り値の組を、2 つの変数に分ける（説明済み）。
    let (sin, cos) = sin_cos(degrees);

    // Transform { 項目, ... } は、項目と同じ名前の変数を、名前だけで渡す省略形（説明済み）。最後の式なので、これが戻り値。
    Transform {
        cos,
        dest,
        flip,
        sin,
        source,
    }
}

// #[cfg(test)] の mod tests は、テストのときだけ組み込む（orient.rs で説明済み）。
#[cfg(test)]
mod tests {
    // use super::{...} は、1 つ上（このファイルの本体）の名前を使う（説明済み）。
    // { } の中に名前を並べると、まとめて取り込める。長いので、rustfmt が 1 行に 1 つずつ並べた形（説明済み）。足した interpolate・pixel_at・premultiplied・weights は、このファイルの本体の関数で、非公開（pub が無い）。子の mod tests からは、親の非公開の名前も使える。
    use super::{
        CloneError, Flip, check_clone, clone_image, interpolate, pixel_at, premultiplied, weights,
    };
    // ほかのファイルの名前は、crate::ファイル名::名前 で取り込む（説明済み）。linear_to_srgb と srgb_to_linear は、色の変換（color.rs）。patch_self は、整数の差だけずらして写す関数（patch.rs）で、clone の結果と比べる相手。region_mask は、多角形から範囲のマスクを作る関数（region.rs）。
    // 足した linear_table は、0〜255 の線形の値の表（[f32; 256]）を作る関数（color.rs）。補間の関数に借りて渡す。
    use crate::color::{linear_table, linear_to_srgb, srgb_to_linear};
    use crate::image::Image;
    use crate::patch::patch_self;
    // MAX_COORD を足して取り込む。上限ちょうどと、上限を超える値を作るのに使う。
    use crate::region::{Bounds, MAX_COORD, Mask, region_mask};

    // 幅 w・高さ h の画像。画素 (x, y) の色は f が決める。
    // impl Fn(u32, u32) -> [u8; 4] は、「画素の位置を受け取って、4 バイトの色を返す関数」なら何でも渡せる引数の型（fill.rs で説明済み）。クロージャでも関数でもよい。
    fn make(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Image {
        // Vec::new() は空の Vec。mut は、あとで書き換える印（gradient.rs で説明済み）。型は、下の extend_from_slice から Vec<u8> と決まる。
        let mut pixels = Vec::new();
        // for 変数 in 範囲 { } は、範囲の値を 1 つずつ取り出して繰り返す（curve.rs で説明済み）。0..h は 0 から h−1。外が行 y、中が列 x で、上の行から、左から右へ並べる。
        for y in 0..h {
            for x in 0..w {
                // f(x, y) は、4 バイトの配列を返す。& で借りて、スライスとして渡す。extend_from_slice は、並びの終わりに、別の並びの中身を足す（説明済み）。
                pixels.extend_from_slice(&f(x, y));
            }
        }
        // Image::new は Result を返す。expect は、Ok なら中身を取り出し、Err ならメッセージで止める（テストの中だけで使ってよい。説明済み）。最後の式なので、これが戻り値。
        Image::new(w, h, pixels).expect("画像を作れる")
    }

    // 画素ごとに色が違う不透明な画像。
    fn coded(w: u32, h: u32) -> Image {
        // make に、クロージャを渡す。|x, y| { ... } は、2 つの引数を取るクロージャ（説明済み）。{ } の最後の式（配列）がクロージャの値。(x * 20 + 3) as u8 の as u8 は、u32 を u8 にする型の変換。整数の as は、入りきらない値は上の桁を捨てる（小数の as のように、端には寄らない）が、ここは 255 以下の値だけ。赤は x、緑は y、青は x と y の両方で変わる。4 つ目の 255 は、不透明。
        make(w, h, |x, y| {
            [
                (x * 20 + 3) as u8,
                (y * 20 + 5) as u8,
                (x * 7 + y * 11) as u8,
                255,
            ]
        })
    }

    // 画素ごとに色が違い、透明度は 4 つ（不透明・半透明・ほぼ透明・透明）の繰り返し。
    fn patterned(w: u32, h: u32) -> Image {
        // make に渡すクロージャ（上と同じ形）。index は、画素の通し番号（y × w + x）。[255, 128, 1, 0][(index % 4) as usize] は、4 つの値の配列を作って、すぐ [番号] で 1 つ取り出す（fill.rs で説明済み）。index % 4 は 0〜3 の繰り返しで、配列の番号は usize なので、as usize にする。赤は index × 13 を 251 で割った余り、緑は 255 から（index × 7 を 251 で割った余り）を引いた値。* と % は同じ強さで、左から順に計算する。どちらも 0〜255 に収まるので、as u8 で値は変わらない。
        make(w, h, |x, y| {
            let index = y * w + x;
            let alpha = [255, 128, 1, 0][(index % 4) as usize];
            [
                (index * 13 % 251) as u8,
                (255 - index * 7 % 251) as u8,
                90,
                alpha,
            ]
        })
    }

    // 画像の画素 (x, y) の 4 バイトを、配列にして返す。
    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        // (…) as usize で、並びの番号にする。1 画素は 4 バイト。
        let at = ((y * image.width() + x) * 4) as usize;
        // image.pixels()[at] は、全バイトのスライスの at 番目。4 つ並べた配列（[u8; 4]）が戻り値。
        [
            image.pixels()[at],
            image.pixels()[at + 1],
            image.pixels()[at + 2],
            image.pixels()[at + 3],
        ]
    }

    // 左上 (x0, y0)・右下 (x1, y1) の長方形の範囲（ぼかし 0）。
    // 引数が 6 つ。x0〜y1 は f64、w と h は u32。
    fn rect(x0: f64, y0: f64, x1: f64, y1: f64, w: u32, h: u32) -> Mask {
        // &[(x0, y0), ...] は、組の配列を借りて、スライスとして渡す（説明済み）。点は、左上 → 右上 → 右下 → 左下の順に回る。region_mask(点の並び, ぼかし, 幅, 高さ) は Result を返し、expect で中身を取り出す（説明済み）。最後の式なので、これが戻り値。
        region_mask(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], 0.0, w, h).expect("範囲を作れる")
    }

    // テストで使う部品。clone_image を呼んで、成功の値を取り出す。引数の型は clone_image と同じ。
    fn run(
        image: &Image,
        mask: &Mask,
        source: (f64, f64),
        dest: (f64, f64),
        rotate: f64,
        flip: Flip,
    ) -> Image {
        // Result を expect で開ける（説明済み）。最後の式なので、これが戻り値。
        clone_image(image, mask, source, dest, rotate, flip).expect("写せる")
    }

    // #[test] は、テストの関数の印（説明済み）。名前は日本語にする決まり（説明済み）。以下のテストも同じ。
    #[test]
    fn 整数の差で回転も反転もなければ_patch_self_と同じ絵になる() {
        let image = patterned(12, 10);
        // 組 4 つの配列。多角形の 4 つの角。
        let polygon = [(3.0, 2.0), (9.0, 3.0), (8.0, 8.0), (2.0, 7.0)];
        // &polygon は、配列を借りて、スライスとして渡す。1.5 は、ぼかし。
        let mask = region_mask(&polygon, 1.5, 12, 10).expect("範囲を作れる");

        // for で、組の配列を 1 つずつ取り出す。(-2, 1) のように、負の数も書ける。offset は、整数の組（x と y のずれ）。
        for offset in [(3, 2), (-2, 1), (5, -4), (1, 0), (0, 3)] {
            // patch_self は、整数の差 offset だけずらした場所から写す（patch.rs）。clone が同じ絵になるはずの、正解。
            let expected = patch_self(&image, &mask, offset).expect("貼れる");
            let dest = (4.25, 3.5);
            // dest.0 は、組の 1 つ目（x）。offset は整数の組なので、f64::from で f64 にして足す。source = dest + offset になる。
            let source = (dest.0 + f64::from(offset.0), dest.1 + f64::from(offset.1));
            // assert_eq!(左, 右) は、等しくなければテストを落とす（curve.rs で説明済み）。Image どうしは、PartialEq があるので比べられる。
            assert_eq!(run(&image, &mask, source, dest, 0.0, Flip::None), expected);
            // 小数の足し引きで、差が整数から 1e-16 ほどずれる値でも同じ絵になる。
            // 同じ名前 dest で隠す（説明済み）。
            let dest = (0.1, 0.2);
            let source = (0.1 + f64::from(offset.0), 0.2 + f64::from(offset.1));
            assert_eq!(run(&image, &mask, source, dest, 0.0, Flip::None), expected);
        }
    }

    #[test]
    fn 動かさない写しは絵をそのまま返す() {
        let image = patterned(6, 6);
        let mask = rect(1.0, 1.0, 5.0, 5.0, 6, 6);

        // assert_eq! の引数が長いので、rustfmt が 1 行に 1 つ並べた形。
        assert_eq!(
            run(&image, &mask, (2.0, 3.0), (2.0, 3.0), 0.0, Flip::None),
            image
        );
        assert_eq!(
            run(&image, &mask, (2.0, 3.0), (2.0, 3.0), 360.0, Flip::None),
            image
        );
    }

    #[test]
    fn 九十度を四回で元の画素に戻る() {
        let image = coded(8, 8);
        let mask = rect(2.0, 2.0, 6.0, 6.0, 8, 8);
        let once = run(&image, &mask, (4.0, 4.0), (4.0, 4.0), 90.0, Flip::None);
        // clone() で複製する。mut は、下の for の中で書き換えるため。
        let mut image_now = image.clone();

        // assert_ne! は、等しくないことを確かめる（curve.rs で説明済み）。90 度回すと、絵が変わる。
        assert_ne!(once, image);
        // for _ in 範囲 は、取り出した値を使わずに、回数だけ繰り返す（_ は「使わない」印。説明済み）。
        for _ in 0..4 {
            // = で、変数 image_now に新しい値を入れ直す（let は付けない。mut の変数だけできる）。
            image_now = run(&image_now, &mask, (4.0, 4.0), (4.0, 4.0), 90.0, Flip::None);
        }
        assert_eq!(image_now, image);
    }

    #[test]
    fn 同じ向きの反転を二回で元に戻る() {
        let image = coded(8, 8);
        let mask = rect(2.0, 2.0, 6.0, 6.0, 8, 8);

        // enum の形の配列を、1 つずつ取り出す。Flip は Copy なので、flip を下で 2 回使える。
        for flip in [Flip::Horizontal, Flip::Vertical] {
            let once = run(&image, &mask, (4.0, 4.0), (4.0, 4.0), 0.0, flip);
            assert_ne!(once, image);
            assert_eq!(run(&once, &mask, (4.0, 4.0), (4.0, 4.0), 0.0, flip), image);
        }
    }

    #[test]
    fn 九十度と百八十度と二百七十度は補間せず画素がそのまま入る() {
        let image = coded(10, 10);
        let mask = rect(0.0, 0.0, 10.0, 10.0, 10, 10);
        // 組の組を作って、2 つの変数に分ける。
        let (source, dest) = ((2.0, 3.0), (4.0, 4.0));
        // 貼る先 (4, 4) に入る元の画素。手計算: 90 度は (y−2, 6−x)、180 度は (5−x, 6−y)、270 度は (5−y, x−1)。
        // for の変数の場所で、組をその場で分ける（(degrees, from)）。要素は (度, (列, 行)) という、入れ子の組。from.0 と from.1 は、入れ子の組の 1 つ目と 2 つ目。
        for (degrees, from) in [(90.0, (2, 2)), (180.0, (1, 2)), (270.0, (1, 3))] {
            let out = run(&image, &mask, source, dest, degrees, Flip::None);
            // assert_eq!(左, 右, "メッセージ") は、失敗したときにメッセージも出す。{degrees} は、変数 degrees をそのまま埋める（stroke.rs で説明済み）。
            assert_eq!(
                pixel(&out, 4, 4),
                pixel(&image, from.0, from.1),
                "{degrees} 度"
            );
            // 入った色は、元の画像のどれかの画素と完全に同じ（混ざっていない）。
            // 型の注釈 Vec<[u8; 4]> で、collect のまとめ先を決める（curve.rs で説明済み）。Vec<[u8; 4]> は、4 バイトの配列を並べた Vec。(0..100).map(クロージャ) で、0〜99 の番号から画素の色を作る。i % 10 が列、i / 10 が行。
            let all: Vec<[u8; 4]> = (0..100).map(|i| pixel(&image, i % 10, i / 10)).collect();
            for y in 0..10 {
                for x in 0..10 {
                    let got = pixel(&out, x, y);
                    // assert!(条件) は、false なら落とす（説明済み）。Vec の contains(&値) は、値が 1 つでも入っているか（範囲の contains とは別のメソッド）。|| は「または」。
                    assert!(got == pixel(&image, x, y) || all.contains(&got));
                }
            }
        }
        // マイナスの向きも同じ。-90 度は 270 度。
        // -90.0 は、負の小数。左右が、どちらも run の戻り値（Image）。
        assert_eq!(
            run(&image, &mask, source, dest, -90.0, Flip::None),
            run(&image, &mask, source, dest, 270.0, Flip::None)
        );
    }

    #[test]
    fn 正の回転は画面で見て時計回りになる() {
        let image = coded(3, 3);
        let mask = rect(0.0, 0.0, 3.0, 3.0, 3, 3);
        let out = run(&image, &mask, (1.5, 1.5), (1.5, 1.5), 90.0, Flip::None);

        // 上の真ん中 (1, 0) が、右の真ん中 (2, 1) へ動く。右の真ん中は、下の真ん中 (1, 2) へ。
        // pixel の戻り値は、4 バイトの配列。配列どうしは == で比べられるので、assert_eq! に渡せる。
        assert_eq!(pixel(&out, 2, 1), pixel(&image, 1, 0));
        assert_eq!(pixel(&out, 1, 2), pixel(&image, 2, 1));
        for y in 0..3 {
            for x in 0..3 {
                // 2 - x は、u32 の引き算。x は 0〜2 なので、負にならない（u32 は負を持てず、引き過ぎるとテストが落ちる）。
                assert_eq!(pixel(&out, x, y), pixel(&image, y, 2 - x));
            }
        }
    }

    #[test]
    fn 反転の向きは水平が左右で垂直が上下() {
        let image = coded(3, 3);
        let mask = rect(0.0, 0.0, 3.0, 3.0, 3, 3);
        let horizontal = run(&image, &mask, (1.5, 1.5), (1.5, 1.5), 0.0, Flip::Horizontal);
        let vertical = run(&image, &mask, (1.5, 1.5), (1.5, 1.5), 0.0, Flip::Vertical);

        for y in 0..3 {
            for x in 0..3 {
                assert_eq!(pixel(&horizontal, x, y), pixel(&image, 2 - x, y));
                assert_eq!(pixel(&vertical, x, y), pixel(&image, x, 2 - y));
            }
        }
    }

    #[test]
    fn 先に反転して次に回す() {
        let image = coded(3, 3);
        let mask = rect(0.0, 0.0, 3.0, 3.0, 3, 3);
        // 引数が長いので、1 行に 1 つ並べた形（説明済み）。
        let out = run(
            &image,
            &mask,
            (1.5, 1.5),
            (1.5, 1.5),
            90.0,
            Flip::Horizontal,
        );

        // 左上 (0, 0) は、左右を入れ替えて右上、時計回りに 90 度で右下 (2, 2) へ（回してから反転なら (0, 0) のまま）。
        assert_eq!(pixel(&out, 2, 2), pixel(&image, 0, 0));
        // 上の真ん中 (1, 0) は、反転しても上の真ん中、回して右の真ん中 (2, 1) へ（回してから反転なら (0, 1)）。
        assert_eq!(pixel(&out, 2, 1), pixel(&image, 1, 0));
    }

    #[test]
    fn 半画素ずれた位置は前後二画素ずつの双三次で混ざる() {
        // 0_u8 は、u8 の 0（説明済み）。8 つの u8 の配列。
        let grays = [0_u8, 50, 100, 150, 200, 250, 30, 90];
        // |x, _| は、2 つの引数のうち 2 つ目（y）を使わないクロージャ。_ は「使わない」印（説明済み）。配列の番号は usize なので、x（u32）は as usize にする（説明済み）。赤・緑・青を同じ値にして灰色にし、4 つ目の 255 で不透明にする。
        let image = make(8, 4, |x, _| {
            [grays[x as usize], grays[x as usize], grays[x as usize], 255]
        });
        let mask = rect(0.0, 0.0, 8.0, 4.0, 8, 4);
        let out = run(&image, &mask, (0.5, 0.0), (0.0, 0.0), 0.0, Flip::None);

        // 貼る先の x = 3 は、元の位置 x = 4（画素 3 と 4 の真ん中）。重みは −1/16, 9/16, 9/16, −1/16。手計算で約 175。
        // zip で、2 つの配列を組にする（説明済み）。.iter() の要素は &u8（借りた値）なので、クロージャの引数 (&gray, weight) の & で、借りた値から u8 の gray を取り出す（パターンに & を付ける書き方）。weight は f32 の値。重み × 線形の値を、sum::<f32>() で全部足す（説明済み）。-0.0625_f32 は、負の f32 の書き方。
        let mixed = [100_u8, 150, 200, 250]
            .iter()
            .zip([-0.0625_f32, 0.5625, 0.5625, -0.0625])
            .map(|(&gray, weight)| weight * srgb_to_linear(gray))
            .sum::<f32>();
        // 関数の戻り値の配列に、そのまま [番号] を付けられる。[3] は 4 バイト目（透明度）。
        assert_eq!(pixel(&out, 3, 1)[3], 255);
        // linear_to_srgb は、線形の値を 8bit の sRGB にする（color.rs）。
        assert_eq!(pixel(&out, 3, 1)[0], linear_to_srgb(mixed));
        // abs_diff は差の絶対値（説明済み）。許す誤差は 1。
        assert!(pixel(&out, 3, 1)[0].abs_diff(175) <= 1);
    }

    #[test]
    fn 二色の市松を斜めに回して写しても二色の間から外れた色が出ない() {
        // 4 画素の升目の市松模様。明るい色と濃い色の 2 色だけで、境目はくっきりしている。
        // [R, G, B, A] の配列（説明済み）。整数に型を書いていないが、下の make のクロージャが [u8; 4] を返すので、u8 の配列に決まる。
        let light = [235, 235, 235, 255];
        // light と同じ形。
        let dark = [30, 70, 150, 255];
        // make にクロージャを渡す（説明済み）。|x, y| で、画素の位置を受け取る。
        let image = make(16, 16, |x, y| {
            // x / 4 は整数の割り算（小数部は捨てる）なので、4 画素ごとに同じ値になる。x / 4 + y / 4 が偶数なら明るい升目、奇数なら濃い升目。% 2 == 0 は、2 で割った余りが 0（偶数）。( ) を付けるのは、% より先に + を計算するため。if ... else の値が、そのままクロージャの値になる（式。下の四十五度のテストでも出る）。light と dark は配列で、中身が Copy なので、使ったあとも下で使える。
            if (x / 4 + y / 4) % 2 == 0 {
                light
            } else {
                dark
            }
        });
        // rect は、長方形の範囲を作る補助（上）。16×16 の画像の全体を範囲にする。
        let mask = rect(0.0, 0.0, 16.0, 16.0, 16, 16);

        // 配列を 1 つずつ取り出す（説明済み）。-30.0 のような負の小数も書ける。angle は、回す度数（f64）。
        for angle in [30.0, 45.0, -30.0, 17.5, 123.0, 200.0] {
            // 元 source と先 dest を同じ点 (8, 8)（画像の真ん中）にして、angle 度だけ回す。Flip::None は反転なし。
            let out = run(&image, &mask, (8.0, 8.0), (8.0, 8.0), angle, Flip::None);
            // 二重の for で、全部の画素を見る。外が行 y、中が列 x（説明済み）。x と y は、pixel の引数の型から u32。
            for y in 0..16 {
                for x in 0..16 {
                    // pixel は上の補助。got は、画素 (x, y) の 4 バイトの配列。
                    let got = pixel(&out, x, y);
                    // 赤・緑・青のどれも、2 色の最小〜最大の中。透明度は 255 のまま。
                    // 0..3 は 0・1・2（赤・緑・青の番号）。channel は、配列の番号に使うので usize になる。
                    for channel in 0..3 {
                        // a.min(b) は、2 つの値の小さいほう。u8 どうしでも使える（f64 の min は説明済み）。light[channel] は、配列の channel 番目。
                        let low = light[channel].min(dark[channel]);
                        // max は、大きいほう。
                        let high = light[channel].max(dark[channel]);
                        // assert!(条件, メッセージ) は、条件が false のときに、メッセージを出して落ちる（assert_eq! のメッセージは説明済み）。
                        // (low..=high) は、high を含む範囲（説明済み）。( ) で包むのは、範囲全体に .contains を付けるため。&got[channel] は、配列の channel 番目を借りる（contains は借りた値を受け取る）。
                        // メッセージの {angle} {x} {y} は、同じ名前の変数を埋める。{got:?} は Debug の形（説明済み）。( ) と「度」はそのままの文字。
                        assert!(
                            (low..=high).contains(&got[channel]),
                            "{angle} 度 ({x}, {y}) {got:?}"
                        );
                    }
                    // got[3] は透明度。assert_eq! の 3 つ目の引数が、落ちたときのメッセージ（説明済み）。
                    assert_eq!(got[3], 255, "{angle} 度 ({x}, {y}) {got:?}");
                }
            }
        }
    }

    #[test]
    fn 半透明の画素を含む絵でも補間の結果は読んだ四かける四の最小と最大に入る() {
        // 透明度が 255・128・1・0 の繰り返しで、色も画素ごとに違う絵。
        // patterned は上の補助。10×10 の画像。
        let image = patterned(10, 10);
        // linear_table() は、8bit の値から線形の値を引く表（[f32; 256]）。下で借りて（&table）渡す。
        let table = linear_table();
        // mut は、あとで書き換える印（説明済み）。整数に型を書いていないので i32。行きすぎた位置の数を数える。
        let mut overshoots = 0;

        // 縁の外にかかる位置（−0.8 や 9.5）も含めて、小数の位置を変えながら見る。
        // 0..30 は 0 から 29。ny と nx は、型を書いていない整数なので i32。
        for ny in 0..30 {
            for nx in 0..30 {
                // 組を作る。f64::from(nx) は、i32 を f64 にする、失敗しない変換（説明済み）。* が先に計算されるので、−0.8 から 0.37 ずつ進む（nx = 29 で約 9.9）。
                let at = (-0.8 + f64::from(nx) * 0.37, -0.8 + f64::from(ny) * 0.37);
                // 確かめる本体の関数。引数は、画像を借りる・表を借りる・位置の組。got は、f64 が 4 つの配列（収めたあとの値）。
                let got = interpolate(&image, &table, at);
                // ここから下の 2 行は、interpolate と同じ（組を分ける let と floor は説明済み）。ix・iy は左上の画素の番号、wx・wy は横と縦の重み。
                let (ix, iy) = (at.0.floor(), at.1.floor());
                let (wx, wy) = (weights(at.0 - ix), weights(at.1 - iy));
                // 読んだ 16 画素の、R・G・B・A（premultiplied）ごとの最小と最大。収めない和も出す。
                // mut は、下の for の中で書き換えるため。[値; 4] と f64::INFINITY は、interpolate と同じ。最小は +∞ から始める。
                let mut low = [f64::INFINITY; 4];
                // 最大は -∞ から始める。
                let mut high = [f64::NEG_INFINITY; 4];
                // 0.0 を 4 つ並べた配列。収める前の和。型は、下で f64 の値を足すので f64 に決まる。
                let mut raw = [0.0; 4];
                // 16 画素を 1 つずつ見る。interpolate の fold と同じ（0..16 は 0 から 15）。
                for n in 0..16 {
                    // interpolate と同じ。% は余り、/ は整数の割り算。i と j は、配列の番号に使うので usize。
                    let (i, j) = (n % 4, n / 4);
                    // premultiplied(画素, 表) は、4 バイトの画素を線形・premultiplied の 4 値にする（上の関数）。引数が長いので、rustfmt が 1 行に 1 つずつ並べた形。
                    let color = premultiplied(
                        // interpolate と同じ番号の出し方（as i64 は説明済み）。pixel_at は、画素の 4 バイトを借りて返す（縁の外は縁の画素）。
                        pixel_at(&image, ix as i64 + i as i64 - 1, iy as i64 + j as i64 - 1),
                        // 表を借りて渡す。
                        &table,
                    );
                    // c は 4 値の番号（R・G・B・A）。配列の番号に使うので usize。
                    for c in 0..4 {
                        // 配列の要素に = で入れ直す（配列が let mut なので書ける）。いまの最小と color[c] の小さいほう。
                        low[c] = low[c].min(color[c]);
                        // 大きいほう。
                        high[c] = high[c].max(color[c]);
                        // += は、左の値に右を足して入れ直す（説明済み）。重み × 重み × 色を足す。interpolate の和と同じ計算で、clamp はしない。
                        raw[c] += wx[i] * wy[j] * color[c];
                    }
                }
                // もう一度、4 値ごとに確かめる。
                for c in 0..4 {
                    // assert!(条件, メッセージ, 引数...) は、条件が false のときに、メッセージを出して落ちる。条件は、最小以上 && 最大以下（&& は「かつ」）。
                    // メッセージの {} は、後ろの引数を順に埋める（got[c]、low[c]、high[c] の順）。{at:?} と {c} は、同じ名前の変数を埋める。2 つの書き方は混ぜて書ける。
                    assert!(
                        got[c] >= low[c] && got[c] <= high[c],
                        "{at:?} チャンネル {c}: {} が {}〜{} の外",
                        got[c],
                        low[c],
                        high[c]
                    );
                    // || は「または」（説明済み）。収める前の和が、最小より小さいか最大より大きければ、行きすぎ。
                    if raw[c] < low[c] || raw[c] > high[c] {
                        // 数を 1 つ増やす。
                        overshoots += 1;
                    }
                }
            }
        }

        // 収めない和が行きすぎる位置が、実際にあること（この試験が、収める処理を見ている印）。
        // overshoots > 0 は、1 回でも数えていれば true。
        assert!(overshoots > 0);
    }

    #[test]
    fn 単調な移り変わりの上では収めても補間の値が変わらない() {
        // 横に 0・50・100・150・200・250 と明るくなる、不透明な灰色。
        // 0_u8 は u8 の 0（説明済み）。6 つの u8 の配列。
        let grays = [0_u8, 50, 100, 150, 200, 250];
        // |x, _| は、y を使わないクロージャ（説明済み）。赤・緑・青を同じ値にして灰色にし、4 つ目の 255 で不透明にする。
        let image = make(6, 3, |x, _| {
            [grays[x as usize], grays[x as usize], grays[x as usize], 255]
        });
        // 8bit から線形への表（上のテストと同じ）。
        let table = linear_table();

        // 位置 (2.5, 1.0) は、画素 1〜4（50〜200）の間。重みは −1/16, 9/16, 9/16, −1/16。
        // 組 (2.5, 1.0) を、そのまま引数に書く。
        let got = interpolate(&image, &table, (2.5, 1.0));
        // 手計算の期待値。iter・zip・map・sum の形は、半画素ずれたテスト（上）と同じ（説明済み）。違いは、f64 で足すこと。srgb_to_linear は f32 を返すので、f64::from で f64 にしてから重みを掛ける。重みの -0.0625_f64 は、f64 の負の数。sum::<f64>() は、f64 で全部足す。
        let expected = [50_u8, 100, 150, 200]
            .iter()
            .zip([-0.0625_f64, 0.5625, 0.5625, -0.0625])
            .map(|(&gray, weight)| weight * f64::from(srgb_to_linear(gray)))
            .sum::<f64>();

        // 小数は丸め誤差が出るので、== ではなく、差の絶対値（abs は説明済み）が 1e-9 より小さいかで比べる。got[0] は赤の値（不透明なので、線形の色そのもの）。メッセージの {got:?} と {expected} は、同じ名前の変数を埋める。
        assert!((got[0] - expected).abs() < 1e-9, "{got:?} {expected}");
        // got[3] は透明度。不透明の画素だけなので、f64 の 1.0 とぴったり等しい。
        assert_eq!(got[3], 1.0);
    }

    #[test]
    fn 四十五度の補間は手計算の値に近い() {
        // 左 6 列は白で、透明度が 40 × x。右 6 列は透明。線形の値で直線なので、双三次の結果は元の位置の直線の値と同じ。
        // if ... else の値が、そのままクロージャの値になる（式。説明済み）。(x * 40) as u8 は、x が 5 以下なので 200 以下で、値は変わらない。
        let image = make(12, 6, |x, _| {
            if x < 6 {
                [255, 255, 255, (x * 40) as u8]
            } else {
                [0, 0, 0, 0]
            }
        });
        let mask = rect(0.0, 0.0, 12.0, 6.0, 12, 6);
        let out = run(&image, &mask, (3.0, 3.0), (9.0, 3.0), 45.0, Flip::None);

        // 貼る先 (10, 3): 中心 (10.5, 3.5) − dest = (1.5, 0.5)。逆回転で (1.5c + 0.5s, −1.5s + 0.5c) = (1.4142, −0.7071)。元の位置は (4.4142, 2.2929)。
        // 透明度は 40 × (4.4142 − 0.5) = 156.57。
        let got = pixel(&out, 10, 3);
        // assert!(条件, メッセージ) は、落ちたときにメッセージも出す（説明済み）。{got:?} は、変数 got を Debug の形で埋める（{:?} は curve.rs で説明済み。{} の中に変数の名前を書ける）。
        assert!(got[3].abs_diff(157) <= 1, "{got:?}");
        assert!(got[0] >= 254 && got[1] >= 254 && got[2] >= 254, "{got:?}");
    }

    #[test]
    fn 元の位置が画像の外の画素は塗らない() {
        let image = coded(4, 4);
        let mask = rect(0.0, 0.0, 4.0, 4.0, 4, 4);
        // 貼る先 (x, y) の元は (x − 2, y − 2)。x か y が 2 より小さければ画像の外。
        let out = run(&image, &mask, (0.0, 0.0), (2.0, 2.0), 0.0, Flip::None);
        // 回した場合も、外は塗らない。
        let turned = run(&image, &mask, (0.5, 0.5), (3.0, 3.0), 30.0, Flip::None);

        for y in 0..4 {
            for x in 0..4 {
                // if ... else の値を、そのまま変数に入れる（式。説明済み）。>= は以上。x - 2 は、x が 2 以上のときだけ計算されるので、u32 が負にならない。
                let expected = if x >= 2 && y >= 2 {
                    pixel(&image, x - 2, y - 2)
                } else {
                    pixel(&image, x, y)
                };
                assert_eq!(pixel(&out, x, y), expected);
            }
        }
        // 貼る先 (0, 0) の元の位置は、中心 (0.5, 0.5) から (3.0, 3.0) を引いた向きを戻した所で、画像の外。
        assert_eq!(pixel(&turned, 0, 0), pixel(&image, 0, 0));
    }

    #[test]
    fn 範囲の外の画素は元のバイトのまま() {
        let image = patterned(12, 12);
        let mask = rect(4.0, 4.0, 8.0, 8.0, 12, 12);
        let out = run(&image, &mask, (3.3, 2.1), (6.0, 6.0), 37.0, Flip::Vertical);

        for y in 0..12 {
            for x in 0..12 {
                // (4..8).contains(&x) は、4 以上 8 未満に x が入るか（説明済み）。範囲の外の画素だけを見る。
                if !(4..8).contains(&x) || !(4..8).contains(&y) {
                    assert_eq!(pixel(&out, x, y), pixel(&image, x, y));
                }
            }
        }
    }

    #[test]
    fn 範囲を元の側に移した四角が画像と重ならなければ誤りになる() {
        let image = coded(4, 4);
        let mask = rect(0.0, 0.0, 2.0, 2.0, 4, 4);
        // bounds() は、値のある範囲 Option<Bounds>（説明済み）。Bounds は Copy なので、下で何度も使える。
        let window = mask.bounds();
        // (4, 4) は組。check_clone の引数の型 (u32, u32) から、整数の型が決まる。
        let size = (4, 4);

        // Err(CloneError::NoOverlap) は、失敗の値。Result どうしを assert_eq! で比べるには、中の型が PartialEq と Debug を持つ必要がある（derive してある）。
        assert_eq!(
            clone_image(&image, &mask, (100.0, 100.0), (0.0, 0.0), 0.0, Flip::None),
            Err(CloneError::NoOverlap)
        );
        assert_eq!(
            check_clone(
                window,
                size,
                (100.0, 100.0),
                (0.0, 0.0),
                90.0,
                Flip::Horizontal
            ),
            Err(CloneError::NoOverlap)
        );
        // 右端がちょうど 0 なら、重ならない。1 画素だけ重なれば通る。
        assert_eq!(
            check_clone(window, size, (0.0, 0.0), (2.0, 0.0), 0.0, Flip::None),
            Err(CloneError::NoOverlap)
        );
        // Ok(()) は、成功で中身が無い値（説明済み）。
        assert_eq!(
            check_clone(window, size, (0.0, 0.0), (1.0, 0.0), 0.0, Flip::None),
            Ok(())
        );
        // 窓が無ければ（値のある画素が無い）、重なりは見ない。
        assert_eq!(
            // None は、「範囲が無い」。Flip::None とは別の、Option の None。型は、引数の Option<Bounds> から決まる。
            check_clone(None, size, (100.0, 100.0), (0.0, 0.0), 0.0, Flip::None),
            Ok(())
        );
    }

    #[test]
    fn rotate_が範囲の外なら誤りになり端の値は通る() {
        // Bounds { 項目: 値, ... } で構造体の値を作り、Some で包む。
        let window = Some(Bounds {
            height: 2,
            width: 2,
            x: 0,
            y: 0,
        });
        // クロージャを変数 check に入れる（pr.rs で説明済み）。外の window を借りて使える。degrees だけ変えて、何度も呼ぶ。
        let check =
            |degrees: f64| check_clone(window, (4, 4), (1.0, 1.0), (1.0, 1.0), degrees, Flip::None);

        assert_eq!(check(360.0), Ok(()));
        assert_eq!(check(-360.0), Ok(()));
        assert_eq!(check(360.5), Err(CloneError::RotateOutOfRange));
        assert_eq!(check(-400.0), Err(CloneError::RotateOutOfRange));
    }

    #[test]
    fn 有限でない値は誤りになる() {
        let window = Some(Bounds {
            height: 2,
            width: 2,
            x: 0,
            y: 0,
        });
        // f64::NAN と f64::INFINITY は、有限でない値（gradient.rs で説明済み）。
        let nan = f64::NAN;
        let inf = f64::INFINITY;
        // 引数の型を書かないクロージャ。型は、中で check_clone に渡すことから決まる。
        let check =
            |source, dest, degrees| check_clone(window, (4, 4), source, dest, degrees, Flip::None);

        // 引数の組のどれか 1 つだけを有限でない値にして、NotFinite になることを確かめる。-inf は、変数の前に - を付けた、負の無限大。
        assert_eq!(
            check((nan, 1.0), (1.0, 1.0), 0.0),
            Err(CloneError::NotFinite)
        );
        assert_eq!(
            check((1.0, inf), (1.0, 1.0), 0.0),
            Err(CloneError::NotFinite)
        );
        assert_eq!(
            check((1.0, 1.0), (-inf, 1.0), 0.0),
            Err(CloneError::NotFinite)
        );
        assert_eq!(
            check((1.0, 1.0), (1.0, nan), 0.0),
            Err(CloneError::NotFinite)
        );
        assert_eq!(
            check((1.0, 1.0), (1.0, 1.0), nan),
            Err(CloneError::NotFinite)
        );
        assert_eq!(
            check((1.0, 1.0), (1.0, 1.0), inf),
            Err(CloneError::NotFinite)
        );
    }

    #[test]
    fn 九十度の倍数でない回転でも画素の中心に重なる画素はそのまま入る() {
        let image = coded(8, 8);
        let mask = rect(0.0, 0.0, 8.0, 8.0, 8, 8);

        // 貼る先 (4, 4) の中心が dest なら、回転の角度によらず元の位置は source (2.5, 3.5) で、画素 (2, 3) の中心。dest が 1e-10 ずれても 1e-9 以内なので同じ。
        // 組の配列を、1 つずつ取り出す。1e-10 は 10 の -10 乗（説明済み）。
        for dest in [(4.5, 4.5), (4.5 + 1e-10, 4.5 - 1e-10)] {
            let out = run(&image, &mask, (2.5, 3.5), dest, 37.0, Flip::Horizontal);
            assert_eq!(pixel(&out, 4, 4), pixel(&image, 2, 3));
        }
    }

    #[test]
    fn 縁にかかる補間は外の画素を縁の画素で代用する() {
        let grays = [0_u8, 50, 100, 150, 200, 250, 30, 90];
        let image = make(8, 4, |x, _| {
            [grays[x as usize], grays[x as usize], grays[x as usize], 255]
        });
        let mask = rect(0.0, 0.0, 8.0, 4.0, 8, 4);
        let out = run(&image, &mask, (0.5, 0.0), (0.0, 0.0), 0.0, Flip::None);

        // 貼る先の x = 0 は、元の位置 x = 1（画素 0 と 1 の真ん中）。左の外の画素は、縁の画素 0 で代用して、元の 4 画素は 0, 0, 50, 100。
        // 重み −1/16, 9/16, 9/16, −1/16 で、線形の値は 9/16 × 0.0319 − 1/16 × 0.1274 ≒ 0.00998。sRGB で約 25。透明にはならない。
        assert_eq!(pixel(&out, 0, 1)[3], 255);
        // assert! のメッセージの {:?} は、あとの引数 pixel(&out, 0, 1) を Debug の形で埋める（curve.rs で説明済み）。引数が長いので、1 行に 1 つ並べた形。
        assert!(
            pixel(&out, 0, 1)[0].abs_diff(25) <= 1,
            "{:?}",
            pixel(&out, 0, 1)
        );
    }

    #[test]
    fn 不透明な白い絵の縁を補間しても半透明にならない() {
        // |_, _| は、2 つの引数をどちらも使わないクロージャ。全部の画素が、同じ白で不透明。
        let image = make(6, 6, |_, _| [255, 255, 255, 255]);
        let mask = rect(0.0, 0.0, 6.0, 6.0, 6, 6);
        // 元の位置が画素の中心から 0.3 ずれて、4×4 が四辺の縁にかかる。
        let out = run(&image, &mask, (0.3, 0.3), (0.0, 0.0), 0.0, Flip::None);

        assert_eq!(out, image);
    }

    #[test]
    fn 位置の値が大きくても九十度は補間せず画素がそのまま入る() {
        // 4096 四方の画像。元の画素 (4000, 4001) だけ色が違う。
        // 配列の repeat(n) は、中身を n 回くり返した Vec を作る（vec![値; 個数] の、4 つの値を 1 まとまりにした版）。4096 × 4096 画素の分。
        let mut pixels = [200_u8, 100, 50, 255].repeat(4096 * 4096);
        // 画素 (4000, 4001) の、並びの中の番号（行 × 幅 + 列、× 4 バイト）。
        let at = (4001 * 4096 + 4000) * 4;
        // pixels[a..b] で、一部を書き換えられる形にして、copy_from_slice で 4 バイトを写す（説明済み）。pixels は mut なので、書き換えられる。
        pixels[at..at + 4].copy_from_slice(&[11, 22, 33, 255]);
        // pixels を渡すと、持ち主が Image に移る（このあと pixels は使えない）。
        let image = Image::new(4096, 4096, pixels).expect("画像を作れる");
        let mask = rect(4000.0, 4000.0, 4004.0, 4004.0, 4096, 4096);
        // 貼る先 (4002, 4001) の元の位置は、(4000, 4002) + 90 度で戻した (0.5, 0.5) = (4000.5, 4001.5)。
        let out = run(
            &image,
            &mask,
            (4000.0, 4002.0),
            (4002.0, 4001.0),
            90.0,
            Flip::None,
        );

        // 4 バイトの配列を、配列の書き方（リテラル）と比べる。
        assert_eq!(pixel(&out, 4002, 4001), [11, 22, 33, 255]);
    }

    #[test]
    fn source_と_dest_の座標が上限ちょうどなら通り上限を超えると誤りになる() {
        // Some(Bounds { 項目: 値, ... }) は、範囲がある（Some）ことを表し、中の Bounds は struct の値を項目の名前つきで作る（region.rs で説明済み）。ここは左上 (0, 0)、幅 2・高さ 2 の窓。項目は名前の順に並べる（rustfmt の決まり）。
        let window = Some(Bounds {
            height: 2,
            width: 2,
            x: 0,
            y: 0,
        });
        // 長い名前 MAX_COORD を、短い変数 max に入れる（f64 のコピー）。
        let max = MAX_COORD;
        // クロージャを変数 check に入れる（説明済み）。source と dest の型は、中の check_clone の引数から決まるので、書かなくてよい。window は外の変数で、クロージャが何度も使う（Option<Bounds> は Copy）。(4, 4) は画像の幅と高さ、0.0 は rotate、Flip::None は裏返さない。
        let check = |source, dest| check_clone(window, (4, 4), source, dest, 0.0, Flip::None);

        // 上限ちょうど（負も）は通る。元の側へ移した四角が画像に重なるよう、差は 1 にしてある。
        // check(...) は、クロージャを関数と同じ形で呼ぶ（説明済み）。(max, -max) は (x, y) の点で、-max は max の符号を反転した値。-max + 1.0 は、(-max) に 1.0 を足す。成功は Ok(()) で、値の無い成功（説明済み）と比べる。
        assert_eq!(check((max, -max), (max - 1.0, -max + 1.0)), Ok(()));
        // source と dest が同じ点（差が 0）でも、上限ちょうどなら通る。
        assert_eq!(check((-max, max), (-max, max)), Ok(()));
        // source と dest の x と y、それぞれが上限を超えたら、OutOfRange（移した四角は画像に重なるが、座標だけで断る）。
        // 組の配列を、source と dest の 2 つの変数に分けて 1 つずつ取り出す（view.rs のテストで説明済み）。4 つの組は、source の x・source の y・dest の x・dest の y のそれぞれが、上限を 1 だけ超える場合。
        for (source, dest) in [
            ((max + 1.0, 0.0), (max, 0.0)),
            ((0.0, -max - 1.0), (0.0, -max)),
            ((max, 0.0), (max + 1.0, 0.0)),
            ((0.0, -max), (0.0, -max - 1.0)),
        ] {
            assert_eq!(
                // assert_eq! の 3 つ目の引数は、落ちたときに出す文。{source:?} は、変数を Debug の形で埋める（説明済み）。どの組で落ちたか分かる。
                check(source, dest),
                Err(CloneError::OutOfRange),
                "{source:?} {dest:?}"
            );
        }
    }
}
