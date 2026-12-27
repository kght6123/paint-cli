// paint patch の計算（DESIGN §4・§5）。範囲の被覆率マスクを使って、画像のほかの場所（self）か外部の画像（external）の画素を、画像に重ねる。ここは計算だけ。
// 重ね方は fill と同じ（fill.rs の composite）。強さ = マスクの値 × 元の画素の透明度。

// use は、別のモジュールの名前を取り込む。crate:: は、このクレートの先頭から。{ } で 2 つ同時に取り込む。
use crate::fill::{Rgba, composite};
// 画像の型と、画像を作れないときの誤りの型。
use crate::image::{Image, ImageError};
// 範囲の被覆率マスク。
// Bounds は、画像の中の長方形（範囲の窓）。
use crate::region::{Bounds, Mask};

// patch self を作れなかった理由。OutsideSource は頼み方の誤り（入力の誤り）、Image は、できた画像を作れなかった内部の誤り。
#[derive(Debug, Eq, PartialEq)]
// enum は、「どれか 1 つ」を表す型。形（バリアント）の中に値を持つものもある（Image(ImageError)）。名前順。
pub enum PatchError {
    Image(ImageError),
    OutsideSource,
}

/// 画像のほかの場所の画素を、範囲のコピー先に重ねる。コピー元 = コピー先 + offset（整数）。
/// コピー元は、いつも重ねる前の画像から読む（コピー元とコピー先が重なっても、先に書いた画素は読まない）。
/// コピー元が画像の外の画素は、透明として扱う（強さ 0 で、触れない）。ただし、窓を offset だけずらした長方形が、画像と 1 画素も重ならないときは、コピー元が無いので Err。offset が (0, 0) のときは、何も変えない。
/// # Errors
/// コピー元が画像とまったく重ならないとき、画像を作れないとき（元の画像と同じ大きさなので、ふつうは起きない）。
pub fn patch_self(image: &Image, mask: &Mask, offset: (i32, i32)) -> Result<Image, PatchError> {
    // 自分自身を自分に重ねても、不透明な画素は変わらないが、半透明な画素は透明度が上がってしまう。何も変えない約束にするため、offset (0, 0) は、そのまま複製する。
    if offset == (0, 0) {
        // return は、関数をここで終える。clone() は、画像の複製。Ok(...) は、成功の値。
        return Ok(image.clone());
    }

    // 窓があるとき（画像の中に値が無いマスクなら、貼る先が無い）、コピー元の長方形が画像と重なるかを確かめる。if let は、Some のときだけ中に入る。? は、Err ならここで関数を終える。
    if let Some(window) = mask.bounds() {
        // 窓と画像の大きさと offset から、コピー元が画像と重なるかを確かめる。
        check_source(window, image.width(), image.height(), offset)?;
    }

    // |x, y| ... はクロージャ（その場で書く無名関数）。外の image と offset をそのまま使える。最後の式に ; が無いので、これが関数の戻り値。map_err(PatchError::Image) は、ImageError を PatchError::Image に包む（形の名前を関数として渡せる）。
    composite(image, mask, |x, y| source_pixel(image, x, y, offset)).map_err(PatchError::Image)
}

// コピー元の長方形（窓 window を offset だけずらしたもの）が、幅 width・高さ height の画像と 1 画素でも重なるかを確かめる。重ならなければ OutsideSource。dry-run も本番も、これを通る。
/// # Errors
/// 窓を offset だけずらした長方形が、画像と 1 画素も重ならないとき。
pub fn check_source(
    // 貼る先の窓（範囲の bbox、ぼかしを含む）。
    window: Bounds,
    // 画像の幅。
    width: u32,
    // 画像の高さ。
    height: u32,
    // コピー元 = コピー先 + offset。
    offset: (i32, i32),
) -> Result<(), PatchError> {
    // i64 に広げて足す（u32 の窓の位置に i32 の offset を足しても、あふれない）。左端と上端。
    let left = i64::from(window.x) + i64::from(offset.0);
    // 上端も同じ。offset.1 は組の 2 つめ。
    let top = i64::from(window.y) + i64::from(offset.1);
    // 重なりの条件は、右端が 0 より大きく、かつ左端が画像の幅より小さい（縦も同じ）。窓は半開区間 [左, 左+幅) なので、右端ちょうどが 0 なら重ならない。&& は「かつ」。
    let across = left + i64::from(window.width) > 0 && left < i64::from(width);
    // 縦の重なり。
    let down = top + i64::from(window.height) > 0 && top < i64::from(height);

    // 横か縦のどちらかが重ならなければ、画像の外。! は反転。
    if !(across && down) {
        // コピー元が画像の外、という誤りで終える。
        return Err(PatchError::OutsideSource);
    }

    // 重なっている。値の無い成功。
    Ok(())
}

// コピー先の画素 (x, y) に重ねる、コピー元の画素。画像の外なら None。
fn source_pixel(image: &Image, x: u32, y: u32, offset: (i32, i32)) -> Option<Rgba> {
    // i64 に広げて足すので、あふれない。u32::try_from は、負の値を弾く。
    let sx = u32::try_from(i64::from(x) + i64::from(offset.0)).ok()?;
    // y も x と同じ。offset.1 は、組（タプル）の 2 つめ。
    let sy = u32::try_from(i64::from(y) + i64::from(offset.1)).ok()?;
    // || は「または」。幅・高さ以上なら、画像の外。
    if sx >= image.width() || sy >= image.height() {
        // None は「コピー元が無い」。
        return None;
    }
    // as usize は、配列の番号に使える整数への型の変換。1 画素が 4 バイトなので、画素の番号に 4 を掛ける。
    let at = (sy as usize * image.width() as usize + sx as usize) * 4;
    // get(a..b) は、範囲が収まれば Some(スライス)、はみ出せば None。? は、None ならその場で None を返す。
    let pixel = image.pixels().get(at..at + 4)?;

    // スライスの 4 バイトを、4 つの u8 の配列（Rgba）にして、Some で包む。
    Some([pixel[0], pixel[1], pixel[2], pixel[3]])
}

// テストのときだけコンパイルする印。
#[cfg(test)]
// tests は、テストをまとめる中のモジュール。
mod tests {
    // super は、ひとつ上（このファイル）のモジュール。
    use super::{PatchError, check_source, patch_self};
    use crate::image::Image;
    use crate::region::{Bounds, Mask, Point, region_mask};

    // 幅 w・高さ h の画像。画素ごとに色が違い、透明度は 4 つ（不透明・半透明・ほぼ透明・透明）の繰り返し。
    // [u8; 4] は、u8 が 4 つの配列。
    fn patterned(width: u32, height: u32, alphas: [u8; 4]) -> Image {
        // Vec は、後ろに足せる並び。mut は、あとで書き換える印。
        let mut pixels = Vec::new();
        // 0..n は、0 から n の手前まで。for は、順に取り出して繰り返す。
        for index in 0..(width * height) {
            // % は余り。try_from は、u8 に入りきらなければ Err。unwrap_or(0) は、Err のとき 0 にする（テストの部品なので、落とさない書き方）。
            let value = u8::try_from(index % 251).unwrap_or(0);
            // alphas[n] は、配列の n 番めの要素。
            let alpha = alphas[usize::try_from(index % 4).unwrap_or(0)];
            // extend_from_slice は、スライスの中身を後ろに足す。&[ ... ] は、4 つの値の配列を借りる。
            pixels.extend_from_slice(&[value, 255 - value, 90, alpha]);
        }
        // expect は、Err ならメッセージつきで落とす（テストの中だけで使う）。
        Image::new(width, height, pixels).expect("作れる")
    }

    // 全部不透明な画像。
    fn opaque(width: u32, height: u32) -> Image {
        // 透明度が全部 255 の画像。
        patterned(width, height, [255, 255, 255, 255])
    }

    // (x, y) の画素の 4 バイトを返す。
    fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        // as usize は、番号に使える整数への型の変換。
        let at = ((y * image.width() + x) * 4) as usize;
        [
            // [at] は、番号で取り出す。
            image.pixels()[at],
            image.pixels()[at + 1],
            image.pixels()[at + 2],
            image.pixels()[at + 3],
        ]
    }

    // 左上 (x0, y0)、右下 (x1, y1) の四角形のマスク（ぼかしあり・なし）。
    fn square(x0: f64, y0: f64, x1: f64, y1: f64, feather: f64, width: u32, height: u32) -> Mask {
        // vec![ ... ] は、Vec を書く記法。Point は (f64, f64) の組。四角形の 4 つの角。
        let polygon: Vec<Point> = vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        // 多角形・ぼかし・画像の大きさから、被覆率のマスクを作る。
        region_mask(&polygon, feather, width, height).expect("作れる")
    }

    #[test]
    fn コピー元はコピー先に_offset_を足した位置の画素になる() {
        let image = opaque(10, 8);
        let mask = square(2.0, 2.0, 5.0, 4.0, 0.0, 10, 8);

        // (3, 2) は、offset の組。
        let patched = patch_self(&image, &mask, (3, 2)).expect("貼れる");

        // コピー先 (2, 2) には、(2+3, 2+2) = (5, 4) の画素が入る。
        for y in 2..4 {
            // 範囲の窓の中の x（2 から 4）。
            for x in 2..5 {
                assert_eq!(
                    pixel(&patched, x, y),
                    pixel(&image, x + 3, y + 2),
                    // assert_eq! の最後の引数は、失敗したときに出すメッセージ。{x} は、変数を埋める。
                    "({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn 負の_offset_は左上のコピー元を指す() {
        let image = opaque(10, 8);
        let mask = square(4.0, 4.0, 6.0, 6.0, 0.0, 10, 8);

        let patched = patch_self(&image, &mask, (-3, -2)).expect("貼れる");

        assert_eq!(pixel(&patched, 4, 4), pixel(&image, 1, 2));
        assert_eq!(pixel(&patched, 5, 5), pixel(&image, 2, 3));
    }

    #[test]
    fn コピー元とコピー先が重なっても重ねる前の画素から読む() {
        let image = opaque(10, 2);
        let mask = square(1.0, 0.0, 9.0, 1.0, 0.0, 10, 2);

        let patched = patch_self(&image, &mask, (-1, 0)).expect("貼れる");

        // 1 画素ずつ左へずらしてコピーする。先に書いた画素を読むと、同じ色が右へ連なる。重ねる前から読めば、元の画像が 1 画素左へずれる。
        for x in 1..9 {
            assert_eq!(pixel(&patched, x, 0), pixel(&image, x - 1, 0), "{x}");
        }
        assert_eq!(pixel(&patched, 0, 0), pixel(&image, 0, 0));
        assert_eq!(pixel(&patched, 9, 0), pixel(&image, 9, 0));
    }

    #[test]
    fn コピー元が画像の外の画素は触らない() {
        let image = opaque(6, 4);
        let mask = square(0.0, 0.0, 6.0, 4.0, 0.0, 6, 4);

        let patched = patch_self(&image, &mask, (4, 3)).expect("貼れる");

        // offset (4, 3) のコピー元は、x が 4 以上・y が 3 以上でないと画像の中に入らない。コピー先で触れるのは、x 0〜1・y 0 だけ。
        for y in 0..4 {
            for x in 0..6 {
                // && は「かつ」。コピー元が画像の中に入るか。
                let source_inside = x + 4 < 6 && y + 3 < 4;
                // if は式。値を返せるので、let にそのまま入れられる。
                let expected = if source_inside {
                    pixel(&image, x + 4, y + 3)
                } else {
                    pixel(&image, x, y)
                };
                assert_eq!(pixel(&patched, x, y), expected, "({x}, {y})");
            }
        }
        // コピー元が画像とまったく重ならない offset (-9, 0) は、触れずに成功するのではなく、断る（下の専用のテストで確かめる）。
        assert_eq!(
            // offset (-9, 0) の結果。
            patch_self(&image, &mask, (-9, 0)),
            // 期待する誤り。
            Err(PatchError::OutsideSource)
        );
        // 右端のちょうど外（コピー元の x が幅と同じ）は、次の行の左端に回り込まず、触らない。offset (4, 1) では、コピー先 x が 2 と 3 のコピー元が幅の外になる。
        let edge = patch_self(&image, &mask, (4, 1)).expect("貼れる");
        assert_eq!(pixel(&edge, 2, 0), pixel(&image, 2, 0));
        assert_eq!(pixel(&edge, 3, 1), pixel(&image, 3, 1));
        // 下端のちょうど外（コピー元の y が高さと同じ）も触らない。
        let bottom = patch_self(&image, &mask, (0, 1)).expect("貼れる");
        assert_eq!(pixel(&bottom, 5, 3), pixel(&image, 5, 3));
    }

    #[test]
    fn コピー元の透明度が強さになり透明なコピー元は触れない() {
        let image = patterned(8, 2, [255, 0, 255, 0]);
        let mask = square(0.0, 0.0, 4.0, 1.0, 0.0, 8, 2);

        let patched = patch_self(&image, &mask, (4, 0)).expect("貼れる");

        // コピー先 (0, 0)・(2, 0) のコピー元 (4, 0)・(6, 0) は不透明（そのまま写る）。(1, 0)・(3, 0) のコピー元は透明（触れない）。
        assert_eq!(pixel(&patched, 0, 0), pixel(&image, 4, 0));
        assert_eq!(pixel(&patched, 2, 0), pixel(&image, 6, 0));
        assert_eq!(pixel(&patched, 1, 0), pixel(&image, 1, 0));
        assert_eq!(pixel(&patched, 3, 0), pixel(&image, 3, 0));
    }

    #[test]
    fn 半透明のコピー元は線形で混ざる() {
        // 白の不透明の 1 画素。
        let mut pixels = vec![255, 255, 255, 255];
        pixels.extend_from_slice(&[255, 0, 0, 128]);
        let image = Image::new(2, 1, pixels).expect("作れる");
        let mask = square(0.0, 0.0, 1.0, 1.0, 0.0, 2, 1);

        let patched = patch_self(&image, &mask, (1, 0)).expect("貼れる");

        // 白の上に、透明度 128 の赤。fill の例と同じ (255, 187, 187, 255)。
        assert_eq!(pixel(&patched, 0, 0), [255, 187, 187, 255]);
    }

    #[test]
    fn 範囲の外とぼかしの外の画素は_8bit_で1つも変わらない() {
        let image = patterned(40, 30, [255, 128, 1, 0]);
        let mask = square(10.0, 8.0, 22.5, 19.5, 2.0, 40, 30);
        // マスクの値を持つ窓。bounds() は Option なので、expect で取り出す。
        let bounds = mask.bounds().expect("範囲がある");

        let patched = patch_self(&image, &mask, (-7, 5)).expect("貼れる");

        // 変わった画素の数を数える変数。
        let mut changed = 0;
        for y in 0..30 {
            for x in 0..40 {
                // 窓の中か。ぼかしを含む窓の外は、1 つも変わってはいけない。
                let inside = x >= bounds.x
                    && x < bounds.x + bounds.width
                    && y >= bounds.y
                    && y < bounds.y + bounds.height;
                if !inside {
                    assert_eq!(pixel(&patched, x, y), pixel(&image, x, y), "({x}, {y})");
                } else if pixel(&patched, x, y) != pixel(&image, x, y) {
                    // += は、足して入れ直す。
                    changed += 1;
                }
            }
        }
        assert!(changed > 100, "範囲の中は貼られている: {changed}");
    }

    #[test]
    fn offset_が0_0なら半透明の画素も含めて何も変わらない() {
        let image = patterned(12, 8, [255, 128, 1, 0]);
        let mask = square(2.0, 1.0, 10.0, 7.0, 1.5, 12, 8);

        let patched = patch_self(&image, &mask, (0, 0)).expect("貼れる");

        assert_eq!(patched, image);
    }

    #[test]
    fn ぼかしの縁は元の画素とコピー元が混ざる() {
        let image = opaque(40, 24);
        let mask = square(10.0, 4.0, 30.0, 20.0, 2.0, 40, 24);

        let patched = patch_self(&image, &mask, (6, 0)).expect("貼れる");

        // 範囲の中ほど（被覆率が 1）はコピー元そのもの。縁（被覆率が 0〜1 の間）は、元の画素とコピー元の間の色になる。
        assert_eq!(pixel(&patched, 20, 12), pixel(&image, 26, 12));
        let edge = pixel(&patched, 9, 12);
        // assert_ne! は、2 つが違うことを確かめる。
        assert_ne!(edge, pixel(&image, 9, 12));
        assert_ne!(edge, pixel(&image, 15, 12));
        // 範囲からぼかしの半径（6）より遠い画素は、元のまま。
        assert_eq!(pixel(&patched, 2, 12), pixel(&image, 2, 12));
    }

    #[test]
    fn 窓をずらした先が画像と1画素も重ならなければ断り_1画素でも重なれば通る() {
        // 窓は x 2〜5（幅 3）・y 1〜3（高さ 2）。画像は 10×8。
        // 全部不透明な 10×8 の画像。
        let image = opaque(10, 8);
        // 窓のマスク（ぼかしなし）。
        let mask = square(2.0, 1.0, 5.0, 3.0, 0.0, 10, 8);
        // 断られたときの期待値（比べるたびに使い回す）。
        let outside = Err(PatchError::OutsideSource);

        // 左へ ずらして、右端ちょうどが 0 になる（x 2+(-5) = -3 から -3+3 = 0）と、重ならない。1 つ手前（-4）なら、コピー元の x 0 の 1 列が重なる。
        assert_eq!(patch_self(&image, &mask, (-5, 0)), outside);
        // 1 列重なるので通る。
        assert!(patch_self(&image, &mask, (-4, 0)).is_ok());
        // 右へずらして、左端がちょうど幅（10）になる（2+8）と、重ならない。1 つ手前（7、左端 9）なら、x 9 の 1 列が重なる。
        assert_eq!(patch_self(&image, &mask, (8, 0)), outside);
        // x 9 の 1 列が重なるので通る。
        assert!(patch_self(&image, &mask, (7, 0)).is_ok());
        // 縦も同じ。窓は y 1〜3（高さ 2）、画像の高さは 8。上は -3（1-3 = -2、-2+2 = 0）で重ならず、-2 で重なる。下は 7（1+7 = 8）で重ならず、6 で重なる。
        assert_eq!(patch_self(&image, &mask, (0, -3)), outside);
        // 上は 1 行重なる。
        assert!(patch_self(&image, &mask, (0, -2)).is_ok());
        // 下は、ちょうど外。
        assert_eq!(patch_self(&image, &mask, (0, 7)), outside);
        // 下は 1 行重なる。
        assert!(patch_self(&image, &mask, (0, 6)).is_ok());
        // 斜めにずれて、横だけ重なっても、縦が重ならなければ断る（横も縦も重なる必要がある）。
        assert_eq!(patch_self(&image, &mask, (0, 20)), outside);
        // 遠い右。
        assert_eq!(patch_self(&image, &mask, (20, 0)), outside);
        // 1 画素でも重なって通ったときは、重ならない側の画素は触らない（透明扱い）。重なる 1 列（コピー元 x 0）だけが、コピー先 x 4 に入る。
        // 1 列だけ重なる貼り付け。
        let partial = patch_self(&image, &mask, (-4, 0)).expect("貼れる");
        // コピー先 x 4 に、コピー元 x 0 の画素が入る。
        assert_eq!(pixel(&partial, 4, 1), pixel(&image, 0, 1));
        // コピー元が画像の外の画素（x 3）は、元のまま。
        assert_eq!(pixel(&partial, 3, 1), pixel(&image, 3, 1));
    }

    #[test]
    fn コピー元の確かめは窓と画像の大きさだけで決まり_offset_が極端でもあふれない() {
        // 貼る先の窓（x 3・y 3・幅 4・高さ 4）。
        let window = Bounds {
            height: 4,
            width: 4,
            x: 3,
            y: 3,
        };

        // 窓 (3, 3, 4, 4) を、画像 10×10 に対して確かめる。offset が 0 なら重なる。i32 の端でも、i64 で足すのであふれず、重ならないと答える。
        assert_eq!(check_source(window, 10, 10, (0, 0)), Ok(()));
        assert_eq!(
            // i32 の最大の offset。
            check_source(window, 10, 10, (i32::MAX, 0)),
            Err(PatchError::OutsideSource)
        );
        assert_eq!(
            // i32 の最小の offset。
            check_source(window, 10, 10, (0, i32::MIN)),
            Err(PatchError::OutsideSource)
        );
    }

    #[test]
    fn 値を持つ範囲が無いマスクは_offset_がどこでも何も変えず成功する() {
        // 画像の外にある多角形のマスク（値を持つ範囲が無い）。貼る先が無いので、コピー元の確かめもしない。
        // 6×4 の画像。
        let image = opaque(6, 4);
        // 画像の外の四角（値を持つ範囲が無いマスク）。
        let mask = square(100.0, 100.0, 105.0, 105.0, 0.0, 6, 4);

        // offset が画像の外を指しても、窓が無いので断らない。
        let patched = patch_self(&image, &mask, (-50, 0)).expect("貼れる");

        // 画像はそのまま。
        assert_eq!(patched, image);
    }
}
