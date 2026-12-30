// paint clone の計算（DESIGN §4・§5 の「3. paint clone」）。絵の source の点が dest の点に重なるように、絵の別の場所を回したり裏返したりして、範囲の窓に重ねる。ここは計算だけ。
// 重ね方は patch と同じ（fill.rs の composite_linear）。強さ = マスクの値 × 元の画素の透明度。元の位置は、重ねる前の絵から読む。

use crate::fill::{LinearPaint, composite_linear};
use crate::image::{Image, ImageError};
use crate::region::{Bounds, Mask};

// 回転は 90 度の倍数かを見る許し幅（90 で割った値の差）。これ以内なら、sin と cos を正確な 0・1・−1 にする。
const QUARTER_TOLERANCE: f64 = 1e-12;
// 元の位置が画素の中心に重なったとみなす許し幅（画素）。
const HIT_TOLERANCE: f64 = 1e-9;
// 双三次（Catmull-Rom 型）の係数 a。
const CUBIC_A: f64 = -0.5;
// rotate の絶対値の上限（度）。
const MAX_ROTATE: f64 = 360.0;

// 写すときの裏返し。Horizontal は左右、Vertical は上下を入れ替える。回すより先に行う。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Flip {
    Horizontal,
    None,
    Vertical,
}

// clone を作れなかった理由。NotFinite・RotateOutOfRange・NoOverlap は頼み方の誤り（入力の誤り）、Image は、できた画像を作れなかった内部の誤り。
#[derive(Debug, Eq, PartialEq)]
pub enum CloneError {
    Image(ImageError),
    // 範囲を元の側に移した四角が、画像と 1 画素も重ならない。
    NoOverlap,
    // source・dest・rotate のどれかが、NaN か無限大。
    NotFinite,
    // rotate が −360〜360 の外。
    RotateOutOfRange,
}

// 貼る先の座標から元の座標へ戻す変換。source を dest に重ね、flip → rotate の順に写す（戻すときは逆順）。
#[derive(Clone, Copy)]
struct Transform {
    cos: f64,
    dest: (f64, f64),
    flip: Flip,
    sin: f64,
    source: (f64, f64),
}

/// 絵の source の点が dest の点に重なるように、絵の別の場所を回したり裏返したりして、範囲に重ねる。回転と反転の中心も、この点。先に裏返し、次に回す。
/// `rotate_degrees` は、画面で見て時計回りが正の度数（−360〜360）。画素の中心から元の位置を逆算し、画素の中心に 1e-9 以内で重なればその色をそのまま、重ならなければ、まわり 4×4 画素の双三次（a = −0.5、リニア・premultiplied）で混ぜる。
/// 元の位置が画像の外の画素は塗らない。マスクが 0 の画素はバイトのまま。回転も反転もなく source と dest が同じなら、画像をそのまま返す。
/// # Errors
/// `check_clone` の誤りのとき（有限でない、rotate が範囲の外、範囲を元の側に移した四角が画像と重ならない）、画像を作れないとき。
pub fn clone_image(
    image: &Image,
    mask: &Mask,
    source: (f64, f64),
    dest: (f64, f64),
    rotate_degrees: f64,
    flip: Flip,
) -> Result<Image, CloneError> {
    let transform = transform_of(source, dest, rotate_degrees, flip);
    let size = (image.width(), image.height());

    // 入力と、範囲を元の側に移した四角を確かめる（dry-run と同じ確かめ）。
    check_clone(mask.bounds(), size, source, dest, rotate_degrees, flip)?;
    // 動かさない写しは、重ねると半透明の画素の透明度が上がるので、複製を返す（patch_self の offset (0, 0) と同じ）。
    if is_identity(transform) {
        return Ok(image.clone());
    }

    composite_linear(image, mask, |x, y, table| {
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
/// source・dest・rotate が有限でない（NotFinite）、rotate が −360〜360 の外（RotateOutOfRange）、重ならない（NoOverlap）。
pub fn check_clone(
    window: Option<Bounds>,
    size: (u32, u32),
    source: (f64, f64),
    dest: (f64, f64),
    rotate_degrees: f64,
    flip: Flip,
) -> Result<(), CloneError> {
    let finite = [source.0, source.1, dest.0, dest.1, rotate_degrees]
        .iter()
        .all(|value| value.is_finite());
    if !finite {
        return Err(CloneError::NotFinite);
    }
    if rotate_degrees.abs() > MAX_ROTATE {
        return Err(CloneError::RotateOutOfRange);
    }
    // 窓が無ければ、貼る先が無いので、重なりは見ない。
    let Some(window) = window else {
        return Ok(());
    };

    let transform = transform_of(source, dest, rotate_degrees, flip);
    let left = f64::from(window.x);
    let top = f64::from(window.y);
    let right = left + f64::from(window.width);
    let bottom = top + f64::from(window.height);
    // 四隅を元の側へ移し、外接する長方形を作る。
    let mapped = [(left, top), (right, top), (left, bottom), (right, bottom)]
        .map(|(x, y)| map_point(transform, x, y));
    let lowest =
        |pick: fn(&(f64, f64)) -> f64| mapped.iter().map(pick).fold(f64::INFINITY, f64::min);
    let highest =
        |pick: fn(&(f64, f64)) -> f64| mapped.iter().map(pick).fold(f64::NEG_INFINITY, f64::max);
    // 半開区間 [0, 幅) と、1 画素でも重なるか。
    let across = highest(|p| p.0) > 0.0 && lowest(|p| p.0) < f64::from(size.0);
    let down = highest(|p| p.1) > 0.0 && lowest(|p| p.1) < f64::from(size.1);
    if !(across && down) {
        return Err(CloneError::NoOverlap);
    }

    Ok(())
}

// 双三次の重み（Catmull-Rom 型）。d は、補間する位置から画素の中心までの距離（0〜2）。
fn kernel(d: f64) -> f64 {
    if d <= 1.0 {
        (CUBIC_A + 2.0) * d * d * d - (CUBIC_A + 3.0) * d * d + 1.0
    } else {
        CUBIC_A * d * d * d - 5.0 * CUBIC_A * d * d + 8.0 * CUBIC_A * d - 4.0 * CUBIC_A
    }
}

// 4 画素分の重み。t は、2 番目の画素の中心から補間する位置までの距離（0 以上 1 未満）。合計は 1。
fn weights(t: f64) -> [f64; 4] {
    [kernel(1.0 + t), kernel(t), kernel(1.0 - t), kernel(2.0 - t)]
}

// 画像の画素 (x, y) の 4 バイト。番号が画像の外なら、いちばん近い縁の画素（補間の 4×4 が縁にかかるときだけ）。
fn pixel_at(image: &Image, x: i64, y: i64) -> &[u8] {
    let col = usize::try_from(x.clamp(0, i64::from(image.width()) - 1)).unwrap_or(0);
    let row = usize::try_from(y.clamp(0, i64::from(image.height()) - 1)).unwrap_or(0);
    let at = (row * image.width() as usize + col) * 4;

    &image.pixels()[at..at + 4]
}

// 4 バイトの画素を、線形・premultiplied の 4 値にする。
fn premultiplied(pixel: &[u8], table: &[f32; 256]) -> [f64; 4] {
    let alpha = f64::from(pixel[3]) / 255.0;
    let linear = |channel: u8| alpha * f64::from(table[usize::from(channel)]);

    [linear(pixel[0]), linear(pixel[1]), linear(pixel[2]), alpha]
}

// 位置 (fx, fy)（画素の中心が整数）のまわり 4×4 画素を、双三次で混ぜた、線形・premultiplied の 4 値。
fn interpolate(image: &Image, table: &[f32; 256], at: (f64, f64)) -> [f64; 4] {
    let (ix, iy) = (at.0.floor(), at.1.floor());
    let (wx, wy) = (weights(at.0 - ix), weights(at.1 - iy));

    (0..16).fold([0.0_f64; 4], |sum, n| {
        let (i, j) = (n % 4, n / 4);
        let pixel = pixel_at(image, ix as i64 + i as i64 - 1, iy as i64 + j as i64 - 1);
        let weight = wx[i] * wy[j];
        let color = premultiplied(pixel, table);

        [0, 1, 2, 3].map(|c| sum[c] + weight * color[c])
    })
}

// 元の位置 (u, v)（画像の座標。画素の中心は x + 0.5）で重ねる色。画像の外なら None。
fn sample(image: &Image, table: &[f32; 256], at: (f64, f64)) -> Option<LinearPaint> {
    let (u, v) = at;
    // NaN も「中に無い」になるように、contains で見る。
    if !(0.0..f64::from(image.width())).contains(&u)
        || !(0.0..f64::from(image.height())).contains(&v)
    {
        return None;
    }
    // 画素の中心を原点にした位置。整数のとき、画素の中心にぴったり重なる。
    let (fx, fy) = (u - 0.5, v - 0.5);
    let (nx, ny) = (fx.round(), fy.round());
    if (fx - nx).abs() <= HIT_TOLERANCE && (fy - ny).abs() <= HIT_TOLERANCE {
        // 画素の色をそのまま使う（composite が 8bit の色を重ねるときと同じ値）。
        let pixel = pixel_at(image, nx as i64, ny as i64);
        let paint = [0, 1, 2].map(|index| table[usize::from(pixel[index])]);
        return Some((paint, f64::from(pixel[3]) / 255.0));
    }

    let sum = interpolate(image, table, (fx, fy));
    // 収めてから straight に戻す（view の拡大・縮小と同じ）。透明なら、重ねるものが無い。
    let alpha = sum[3].clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return None;
    }
    let straight = |value: f64| (value / alpha).clamp(0.0, 1.0) as f32;

    Some((
        [straight(sum[0]), straight(sum[1]), straight(sum[2])],
        alpha,
    ))
}

// 貼る先の座標 (x, y)（画像の座標。画素の中心は x + 0.5）から、元の座標を求める。dest を原点に逆回転・逆反転して、source に足す。
fn map_point(t: Transform, x: f64, y: f64) -> (f64, f64) {
    let (dx, dy) = (x - t.dest.0, y - t.dest.1);
    // 回転（時計回りが正）を戻す。
    let (rx, ry) = (t.cos * dx + t.sin * dy, t.cos * dy - t.sin * dx);
    // 反転を戻す。
    let (fx, fy) = match t.flip {
        Flip::Horizontal => (-rx, ry),
        Flip::None => (rx, ry),
        Flip::Vertical => (rx, -ry),
    };

    (t.source.0 + fx, t.source.1 + fy)
}

// 回転も反転もなく、source と dest が同じか。
fn is_identity(t: Transform) -> bool {
    t.flip == Flip::None && t.sin == 0.0 && t.cos == 1.0 && t.source == t.dest
}

// 度から (sin, cos) を求める。90 度の倍数は、正確な 0・1・−1 にする。
fn sin_cos(degrees: f64) -> (f64, f64) {
    let quarters = degrees / 90.0;
    let turns = quarters.round();
    if (quarters - turns).abs() > QUARTER_TOLERANCE {
        let radians = degrees * std::f64::consts::PI / 180.0;
        return (libm::sin(radians), libm::cos(radians));
    }

    match (turns as i64).rem_euclid(4) {
        1 => (1.0, 0.0),
        2 => (0.0, -1.0),
        3 => (-1.0, 0.0),
        _ => (0.0, 1.0),
    }
}

fn transform_of(source: (f64, f64), dest: (f64, f64), degrees: f64, flip: Flip) -> Transform {
    let (sin, cos) = sin_cos(degrees);

    Transform {
        cos,
        dest,
        flip,
        sin,
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::{CloneError, Flip, check_clone, clone_image};
    use crate::color::{linear_to_srgb, srgb_to_linear};
    use crate::image::Image;
    use crate::patch::patch_self;
    use crate::region::{Bounds, Mask, region_mask};

    // 幅 w・高さ h の画像。画素 (x, y) の色は f が決める。
    fn make(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Image {
        let mut pixels = Vec::new();
        for y in 0..h {
            for x in 0..w {
                pixels.extend_from_slice(&f(x, y));
            }
        }
        Image::new(w, h, pixels).expect("画像を作れる")
    }

    // 画素ごとに色が違う不透明な画像。
    fn coded(w: u32, h: u32) -> Image {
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

    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * image.width() + x) * 4) as usize;
        [
            image.pixels()[at],
            image.pixels()[at + 1],
            image.pixels()[at + 2],
            image.pixels()[at + 3],
        ]
    }

    // 左上 (x0, y0)・右下 (x1, y1) の長方形の範囲（ぼかし 0）。
    fn rect(x0: f64, y0: f64, x1: f64, y1: f64, w: u32, h: u32) -> Mask {
        region_mask(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], 0.0, w, h).expect("範囲を作れる")
    }

    fn run(
        image: &Image,
        mask: &Mask,
        source: (f64, f64),
        dest: (f64, f64),
        rotate: f64,
        flip: Flip,
    ) -> Image {
        clone_image(image, mask, source, dest, rotate, flip).expect("写せる")
    }

    #[test]
    fn 整数の差で回転も反転もなければ_patch_self_と同じ絵になる() {
        let image = patterned(12, 10);
        let polygon = [(3.0, 2.0), (9.0, 3.0), (8.0, 8.0), (2.0, 7.0)];
        let mask = region_mask(&polygon, 1.5, 12, 10).expect("範囲を作れる");

        for offset in [(3, 2), (-2, 1), (5, -4), (1, 0), (0, 3)] {
            let expected = patch_self(&image, &mask, offset).expect("貼れる");
            let dest = (4.25, 3.5);
            let source = (dest.0 + f64::from(offset.0), dest.1 + f64::from(offset.1));
            assert_eq!(run(&image, &mask, source, dest, 0.0, Flip::None), expected);
            // 小数の足し引きで、差が整数から 1e-16 ほどずれる値でも同じ絵になる。
            let dest = (0.1, 0.2);
            let source = (0.1 + f64::from(offset.0), 0.2 + f64::from(offset.1));
            assert_eq!(run(&image, &mask, source, dest, 0.0, Flip::None), expected);
        }
    }

    #[test]
    fn 動かさない写しは絵をそのまま返す() {
        let image = patterned(6, 6);
        let mask = rect(1.0, 1.0, 5.0, 5.0, 6, 6);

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
        let mut image_now = image.clone();

        assert_ne!(once, image);
        for _ in 0..4 {
            image_now = run(&image_now, &mask, (4.0, 4.0), (4.0, 4.0), 90.0, Flip::None);
        }
        assert_eq!(image_now, image);
    }

    #[test]
    fn 同じ向きの反転を二回で元に戻る() {
        let image = coded(8, 8);
        let mask = rect(2.0, 2.0, 6.0, 6.0, 8, 8);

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
        let (source, dest) = ((2.0, 3.0), (4.0, 4.0));
        // 貼る先 (4, 4) に入る元の画素。手計算: 90 度は (y−2, 6−x)、180 度は (5−x, 6−y)、270 度は (5−y, x−1)。
        for (degrees, from) in [(90.0, (2, 2)), (180.0, (1, 2)), (270.0, (1, 3))] {
            let out = run(&image, &mask, source, dest, degrees, Flip::None);
            assert_eq!(
                pixel(&out, 4, 4),
                pixel(&image, from.0, from.1),
                "{degrees} 度"
            );
            // 入った色は、元の画像のどれかの画素と完全に同じ（混ざっていない）。
            let all: Vec<[u8; 4]> = (0..100).map(|i| pixel(&image, i % 10, i / 10)).collect();
            for y in 0..10 {
                for x in 0..10 {
                    let got = pixel(&out, x, y);
                    assert!(got == pixel(&image, x, y) || all.contains(&got));
                }
            }
        }
        // マイナスの向きも同じ。-90 度は 270 度。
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
        assert_eq!(pixel(&out, 2, 1), pixel(&image, 1, 0));
        assert_eq!(pixel(&out, 1, 2), pixel(&image, 2, 1));
        for y in 0..3 {
            for x in 0..3 {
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
        let grays = [0_u8, 50, 100, 150, 200, 250, 30, 90];
        let image = make(8, 4, |x, _| {
            [grays[x as usize], grays[x as usize], grays[x as usize], 255]
        });
        let mask = rect(0.0, 0.0, 8.0, 4.0, 8, 4);
        let out = run(&image, &mask, (0.5, 0.0), (0.0, 0.0), 0.0, Flip::None);

        // 貼る先の x = 3 は、元の位置 x = 4（画素 3 と 4 の真ん中）。重みは −1/16, 9/16, 9/16, −1/16。手計算で約 175。
        let mixed = [100_u8, 150, 200, 250]
            .iter()
            .zip([-0.0625_f32, 0.5625, 0.5625, -0.0625])
            .map(|(&gray, weight)| weight * srgb_to_linear(gray))
            .sum::<f32>();
        assert_eq!(pixel(&out, 3, 1)[3], 255);
        assert_eq!(pixel(&out, 3, 1)[0], linear_to_srgb(mixed));
        assert!(pixel(&out, 3, 1)[0].abs_diff(175) <= 1);
    }

    #[test]
    fn 四十五度の補間は手計算の値に近い() {
        // 左 6 列は白で、透明度が 40 × x。右 6 列は透明。線形の値で直線なので、双三次の結果は元の位置の直線の値と同じ。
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
        let window = mask.bounds();
        let size = (4, 4);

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
        assert_eq!(
            check_clone(window, size, (0.0, 0.0), (1.0, 0.0), 0.0, Flip::None),
            Ok(())
        );
        // 窓が無ければ（値のある画素が無い）、重なりは見ない。
        assert_eq!(
            check_clone(None, size, (100.0, 100.0), (0.0, 0.0), 0.0, Flip::None),
            Ok(())
        );
    }

    #[test]
    fn rotate_が範囲の外なら誤りになり端の値は通る() {
        let window = Some(Bounds {
            height: 2,
            width: 2,
            x: 0,
            y: 0,
        });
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
        let nan = f64::NAN;
        let inf = f64::INFINITY;
        let check =
            |source, dest, degrees| check_clone(window, (4, 4), source, dest, degrees, Flip::None);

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
        assert!(
            pixel(&out, 0, 1)[0].abs_diff(25) <= 1,
            "{:?}",
            pixel(&out, 0, 1)
        );
    }

    #[test]
    fn 不透明な白い絵の縁を補間しても半透明にならない() {
        let image = make(6, 6, |_, _| [255, 255, 255, 255]);
        let mask = rect(0.0, 0.0, 6.0, 6.0, 6, 6);
        // 元の位置が画素の中心から 0.3 ずれて、4×4 が四辺の縁にかかる。
        let out = run(&image, &mask, (0.3, 0.3), (0.0, 0.0), 0.0, Flip::None);

        assert_eq!(out, image);
    }

    #[test]
    fn 位置の値が大きくても九十度は補間せず画素がそのまま入る() {
        // 4096 四方の画像。元の画素 (4000, 4001) だけ色が違う。
        let mut pixels = [200_u8, 100, 50, 255].repeat(4096 * 4096);
        let at = (4001 * 4096 + 4000) * 4;
        pixels[at..at + 4].copy_from_slice(&[11, 22, 33, 255]);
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

        assert_eq!(pixel(&out, 4002, 4001), [11, 22, 33, 255]);
    }
}
