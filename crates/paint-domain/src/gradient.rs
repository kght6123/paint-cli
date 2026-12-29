// paint gradient の計算（DESIGN §5 の「2. region add --smooth と paint gradient」）。範囲の被覆率マスクを使って、画像を、移り変わる色で塗る。ここは計算だけ。
// 色は 2〜16 色を start から end までに等間隔で並べ、間の色は OKLab で混ぜる。混ぜるときはアルファを掛けた値（premultiplied）で混ぜるので、透明へ薄れる塗りでも、間に別の色が出ない。
// 塗り方（範囲のぼかし、アルファ、リニアでの合成）は fill と同じ（fill.rs の composite_linear）。全部同じ色なら、fill と同じ絵になる。

use crate::color::srgb_to_linear_f64;
use crate::fill::{LinearPaint, Rgba, composite_linear};
use crate::image::{Image, ImageError};
// pick.rs の OKLab の行列を使う。逆の行列は、ここで作る。
use crate::pick::{TO_LMS, TO_OKLAB, dot, linear_to_oklab};
use crate::region::{Mask, Point};

// 色の数の下限と上限（--colors は 2〜16 色）。
const MIN_COLORS: usize = 2;
const MAX_COLORS: usize = 16;

// OKLab → LMS の立方根、LMS の立方根の値 → LMS の行列。pick.rs の行列の逆（コンパイルのときに計算する）。
const FROM_OKLAB: [[f64; 3]; 3] = invert(TO_OKLAB);
const FROM_LMS: [[f64; 3]; 3] = invert(TO_LMS);

// 色の並べ方の誤り。BadColorCount は色の数が 2〜16 の外、NotFinite は start か end の座標が有限の数でない（NaN・±inf）、SamePoints は start と end が同じ点、Image は結果の画像を作れなかった（内部の誤り）。
#[derive(Debug, Eq, PartialEq)]
pub enum GradientError {
    BadColorCount,
    Image(ImageError),
    NotFinite,
    SamePoints,
}

// 色の位置（t）の決め方。Linear は start → end の向きの射影、Radial は start を中心、end までの距離を半径とする円。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shape {
    Linear,
    Radial,
}

// 並べる色 1 つ。color は指定された 8bit の色（端と同じ色の所で、そのまま使う）。premultiplied は、OKLab の L・a・b にアルファを掛けた 3 つと、アルファ（0.0〜1.0）。
struct Stop {
    color: Rgba,
    premultiplied: [f64; 4],
}

// 色の位置を決める軸。size は、Linear では start → end の長さの 2 乗、Radial では半径。
struct Axis {
    delta: Point,
    shape: Shape,
    size: f64,
    start: Point,
}

impl Stop {
    // 8bit の色を、線形にして OKLab に直し、アルファを掛ける。
    fn new(color: Rgba) -> Self {
        let linear = [color[0], color[1], color[2]].map(srgb_to_linear_f64);
        let alpha = f64::from(color[3]) / 255.0;
        let [l, a, b] = linear_to_oklab(linear);

        Self {
            color,
            premultiplied: [l * alpha, a * alpha, b * alpha, alpha],
        }
    }
}

impl Axis {
    fn new(shape: Shape, start: Point, end: Point) -> Self {
        let delta = (end.0 - start.0, end.1 - start.1);
        let size = match shape {
            Shape::Linear => delta.0 * delta.0 + delta.1 * delta.1,
            Shape::Radial => libm::hypot(delta.0, delta.1),
        };

        Self {
            delta,
            shape,
            size,
            start,
        }
    }

    // 画素 (x, y) の色の位置（0.0〜1.0）。画素の中心 (x + 0.5, y + 0.5) で決める。手前と先、円の外は、端に収める。
    fn position(&self, x: u32, y: u32) -> f64 {
        let from_start = (
            f64::from(x) + 0.5 - self.start.0,
            f64::from(y) + 0.5 - self.start.1,
        );
        let t = match self.shape {
            Shape::Linear => {
                (from_start.0 * self.delta.0 + from_start.1 * self.delta.1) / self.size
            }
            Shape::Radial => libm::hypot(from_start.0, from_start.1) / self.size,
        };

        t.clamp(0.0, 1.0)
    }
}

/// 画像のうち、マスクが 0 でない画素に、`colors` を `start` から `end` までに等間隔で並べた色を重ねる（source-over）。重ね方は `fill_image` と同じ。
/// `Shape::Linear` は `start` から `end` への向きに変わり、その手前と先は端の色。`Shape::Radial` は `start` を中心、`end` までの距離を半径とする円で、外は最後の色。
/// 間の色は、OKLab にアルファを掛けた値で混ぜる。全部同じ色なら、`fill_image` と同じ絵になる。マスクが 0 の画素は、バイトを 1 つも変えない。
/// # Errors
/// 色の数が 2〜16 の外のとき、`start` か `end` の座標が有限の数でないとき、`start` と `end` が同じ点のとき、画像を作れないとき。
pub fn gradient_image(
    image: &Image,
    mask: &Mask,
    colors: &[Rgba],
    shape: Shape,
    start: Point,
    end: Point,
) -> Result<Image, GradientError> {
    if !(MIN_COLORS..=MAX_COLORS).contains(&colors.len()) {
        return Err(GradientError::BadColorCount);
    }
    if ![start.0, start.1, end.0, end.1]
        .iter()
        .all(|v| v.is_finite())
    {
        return Err(GradientError::NotFinite);
    }
    if start == end {
        return Err(GradientError::SamePoints);
    }
    let stops: Vec<Stop> = colors.iter().map(|color| Stop::new(*color)).collect();
    let axis = Axis::new(shape, start, end);

    composite_linear(image, mask, |x, y, table| {
        Some(color_at(&stops, axis.position(x, y), table))
    })
    .map_err(GradientError::Image)
}

// 3×3 の行列の逆行列（余因子を行列式で割る）。行列式が 0 の行列は渡さない（OKLab の行列は、0 ではない）。
const fn invert(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
    let c01 = m[1][2] * m[2][0] - m[1][0] * m[2][2];
    let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
    let det = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;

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
fn oklab_to_linear(lab: [f64; 3]) -> [f64; 3] {
    let lms = FROM_OKLAB.map(|row| {
        let root = dot(row, lab);
        root * root * root
    });

    FROM_LMS.map(|row| dot(row, lms))
}

// 位置 t（0.0〜1.0）の色。stops は等間隔に並んでいる。ちょうど色の位置、端、隣と同じ色の間は、指定された色をそのまま返す（fill と同じバイトになるように）。
fn color_at(stops: &[Stop], t: f64, table: &[f32; 256]) -> LinearPaint {
    let last = stops.len() - 1;
    let scaled = t * last as f64;
    let index = (scaled as usize).min(last);
    let ratio = scaled - index as f64;
    let (from, to) = (&stops[index], &stops[(index + 1).min(last)]);

    if ratio <= 0.0 || from.color == to.color {
        return exact(from.color, table);
    }

    mix(from, to, ratio)
}

// 指定された 8bit の色を、線形の色と透明度にする（fill と同じ変え方）。
fn exact(color: Rgba, table: &[f32; 256]) -> LinearPaint {
    let paint = [
        table[usize::from(color[0])],
        table[usize::from(color[1])],
        table[usize::from(color[2])],
    ];

    (paint, f64::from(color[3]) / 255.0)
}

// 2 つの色を、割合 ratio（0.0 より大きく 1.0 より小さい）で混ぜる。premultiplied の 4 つの値を線形に混ぜ、アルファで割って straight に戻す。アルファが 0 の所は、色も 0。
fn mix(from: &Stop, to: &Stop, ratio: f64) -> LinearPaint {
    let mixed: [f64; 4] = std::array::from_fn(|i| {
        from.premultiplied[i] * (1.0 - ratio) + to.premultiplied[i] * ratio
    });
    let alpha = mixed[3].clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return ([0.0; 3], 0.0);
    }
    let linear = oklab_to_linear([mixed[0] / alpha, mixed[1] / alpha, mixed[2] / alpha]);

    (linear.map(|value| value.clamp(0.0, 1.0) as f32), alpha)
}

#[cfg(test)]
mod tests {
    use super::{
        GradientError, Shape, Stop, color_at, gradient_image, linear_to_oklab, oklab_to_linear,
    };
    use crate::color::linear_table;
    use crate::fill::{Rgba, fill_image};
    use crate::image::Image;
    use crate::region::{Mask, Point, region_mask};

    const RED: Rgba = [255, 0, 0, 255];
    const BLUE: Rgba = [0, 0, 255, 255];

    // 画素ごとに色と透明度が違う画像（fill のテストと同じ作り）。
    fn patterned(width: u32, height: u32) -> Image {
        let mut pixels = Vec::new();
        for index in 0..(width * height) {
            let value = u8::try_from(index % 251).unwrap_or(0);
            let alpha = [255, 128, 1, 0][usize::try_from(index % 4).unwrap_or(0)];
            pixels.extend_from_slice(&[value, 255 - value, 90, alpha]);
        }
        Image::new(width, height, pixels).expect("作れる")
    }

    // 画素 (x, y) の 4 バイト。
    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * image.width() + x) * 4) as usize;
        let bytes = &image.pixels()[at..at + 4];
        [bytes[0], bytes[1], bytes[2], bytes[3]]
    }

    // 左上 (x0, y0)、右下 (x1, y1) の四角形のマスク。
    fn square(x0: f64, y0: f64, x1: f64, y1: f64, feather: f64, width: u32, height: u32) -> Mask {
        let polygon: Vec<Point> = vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        region_mask(&polygon, feather, width, height).expect("作れる")
    }

    // 画像の全部を覆うマスク。
    fn whole(width: u32, height: u32) -> Mask {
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
        Image::new(width, height, vec![0; (width * height * 4) as usize]).expect("作れる")
    }

    #[test]
    fn 両端の色が指定どおりになり手前と先は端の色になる() {
        let image = blank(10, 1);
        let mask = whole(10, 1);

        // 画素 2 の中心が start、画素 7 の中心が end。
        let painted = gradient_image(
            &image,
            &mask,
            &[RED, BLUE],
            Shape::Linear,
            (2.5, 0.5),
            (7.5, 0.5),
        )
        .expect("塗れる");

        for x in 0..=2 {
            assert_eq!(pixel(&painted, x, 0), RED, "x = {x}");
        }
        for x in 7..10 {
            assert_eq!(pixel(&painted, x, 0), BLUE, "x = {x}");
        }
    }

    #[test]
    fn 全部同じ色なら_fill_と_8bit_まで同じ絵になる() {
        let image = patterned(30, 20);
        let mask = square(4.0, 3.0, 25.5, 16.5, 2.0, 30, 20);

        for color in [[10, 200, 30, 255], [250, 10, 10, 200], [40, 90, 200, 128]] {
            let expected = fill_image(&image, &mask, color).expect("塗れる");
            for shape in [Shape::Linear, Shape::Radial] {
                let painted = gradient_image(
                    &image,
                    &mask,
                    &[color, color, color],
                    shape,
                    (5.0, 4.0),
                    (20.0, 12.0),
                )
                .expect("塗れる");

                assert_eq!(painted, expected, "{color:?} {shape:?}");
            }
        }
    }

    #[test]
    fn 中間の色は_oklab_の補間になる() {
        // 赤と青の OKLab は、(0.62795536, 0.22486306, 0.12584630) と (0.45201372, -0.03245698, -0.31152815)。真ん中は、その平均 (0.53998454, 0.09620304, -0.09284092)。
        // 線形 sRGB に戻した値（手計算）は (0.26373429, 0.08657168, 0.36282427)。sRGB の 8bit にすると (140, 83, 162)。
        let stops = [Stop::new(RED), Stop::new(BLUE)];
        let (paint, alpha) = color_at(&stops, 0.5, &linear_table());
        let expected = [0.263_734_29, 0.086_571_68, 0.362_824_27];

        for (value, want) in paint.iter().zip(expected) {
            assert!((f64::from(*value) - want).abs() < 1e-6, "{paint:?}");
        }
        assert!((alpha - 1.0).abs() < 1e-12);

        let painted = gradient_image(
            &blank(3, 1),
            &whole(3, 1),
            &[RED, BLUE],
            Shape::Linear,
            (0.5, 0.5),
            (2.5, 0.5),
        )
        .expect("塗れる");
        assert_eq!(pixel(&painted, 1, 0), [140, 83, 162, 255]);
    }

    #[test]
    fn 半透明と不透明の間の色は割って戻した色とアルファが手計算と合う() {
        // 赤（アルファ 128）と青（アルファ 255）の真ん中。OKLab にアルファを掛けた値を平均し、アルファ 0.75098039 で割る。
        // 割って戻した OKLab は (0.51081406, 0.05354032, -0.16535601)。線形 sRGB は (0.13086712, 0.07568795, 0.53924584)。
        let stops = [Stop::new([255, 0, 0, 128]), Stop::new(BLUE)];
        let (paint, alpha) = color_at(&stops, 0.5, &linear_table());
        let expected = [0.130_867_12, 0.075_687_95, 0.539_245_84];

        for (value, want) in paint.iter().zip(expected) {
            assert!((f64::from(*value) - want).abs() < 1e-5, "{paint:?}");
        }
        assert!((alpha - 0.750_980_39).abs() < 1e-7, "{alpha}");
    }

    #[test]
    fn 三つ以上の色は等間隔に並ぶ() {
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

        assert_eq!(pixel(&painted, 0, 0), RED);
        assert_eq!(pixel(&painted, 2, 0), green);
        assert_eq!(pixel(&painted, 4, 0), BLUE);
    }

    #[test]
    fn 透明へ薄れる塗りでも間に別の色が出ない() {
        // 赤から、色の違う透明（黒・青）へ。どの画素も、色は赤のまま、透明度だけが下がる。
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

            let mut previous = 256;
            for x in 0..8 {
                let [r, g, b, a] = pixel(&painted, x, 0);
                assert_eq!([r, g, b], [255, 0, 0], "x = {x}");
                assert!(i32::from(a) < previous, "x = {x}: {a} < {previous}");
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
        let result = gradient_image(
            &blank(4, 4),
            &whole(4, 4),
            &[RED, BLUE],
            Shape::Linear,
            (1.5, 2.5),
            (1.5, 2.5),
        );

        assert_eq!(result, Err(GradientError::SamePoints));
    }

    #[test]
    fn start_か_end_が有限の数でなければ誤りになる() {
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
        for count in [0, 1, 17, 40] {
            let colors = vec![RED; count];
            let result = gradient_image(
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

        let mut changed = 0;
        for y in 0..30 {
            for x in 0..40 {
                let inside = x >= bounds.x
                    && x < bounds.x + bounds.width
                    && y >= bounds.y
                    && y < bounds.y + bounds.height;
                if !inside || mask.get(x, y) == 0.0 {
                    assert_eq!(pixel(&painted, x, y), pixel(&image, x, y), "({x}, {y})");
                } else if pixel(&painted, x, y) != pixel(&image, x, y) {
                    changed += 1;
                }
            }
        }
        assert!(changed > 100, "範囲の中は塗られている: {changed}");
    }

    #[test]
    fn oklab_と線形の往復が_1e_6_以内で元に戻る() {
        let steps = [0.0, 0.05, 0.2, 0.5, 0.8, 0.95, 1.0];
        for r in steps {
            for g in steps {
                for b in steps {
                    let back = oklab_to_linear(linear_to_oklab([r, g, b]));

                    for (got, want) in back.iter().zip([r, g, b]) {
                        assert!((got - want).abs() < 1e-6, "{back:?} {r} {g} {b}");
                    }
                }
            }
        }
    }
}
