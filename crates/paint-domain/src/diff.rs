// paint diff の計算。2 枚の画像を画素ごとに比べて、変わった画素の数・変わった範囲（bbox）・チャンネルごとの差の最大を数え、見比べる 4 枚の画像（before・after・absdiff・bbox）を作る。
// 大きさが違う 2 枚は、2 枚が入る大きさ（幅も高さも大きいほう）の台紙に左上を合わせて置き、画像の外は透明（0, 0, 0, 0）として比べる。

// use は、他のファイルの名前を使えるようにする。crate:: は、このクレートの一番上から数えたパス。MAX_BYTES は画素列の大きさの上限（image.rs）。
use crate::image::{Image, ImageError, MAX_BYTES};
use crate::region::Bounds;

// bbox の画像に描く枠の色。不透明の赤。
// [u8; 4] は、u8（0〜255 の整数）がちょうど 4 つ並んだ配列の型。
const RED: [u8; 4] = [255, 0, 0, 255];

// 比べた結果。bbox は変わった画素を全部含む最小の長方形（変わった画素が無ければ None）。changed_pixels は、4 つのチャンネル（赤・緑・青・透明度）のどれかが違う画素の数。max_channel_diff は、チャンネルごとの差（絶対値）の最大。
// 台紙の大きさ（canvas_width × canvas_height）は、2 枚の幅と高さの大きいほう。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diff {
    pub bbox: Option<Bounds>,
    pub canvas_height: u32,
    pub canvas_width: u32,
    pub changed_pixels: u64,
    pub images: DiffImages,
    pub max_channel_diff: [u8; 4],
}
// 上の Diff は、derive の Eq・PartialEq で == を使える。Option<Bounds> は、範囲があるか（Some）無いか（None）。

// 見比べる 4 枚の画像。どれも台紙と同じ大きさ。absdiff は赤・緑・青が差の絶対値で、透明度は 255 に固定（透明度の差は max_channel_diff の a で見る）。透明度だけが変わった画素は、absdiff では黒のままで見えない（changed_pixels・bbox・max_channel_diff.a には出る）。bbox は after に、変わった範囲の赤い枠（1 画素の太さ）を描いたもの。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffImages {
    pub absdiff: Image,
    pub after: Image,
    pub before: Image,
    pub bbox: Image,
}

// 数えた途中の値。extent は、変わった画素の左・上・右・下の端（右と下は、その画素を含む番号）。
struct Scan {
    changed: u64,
    extent: Option<[u32; 4]>,
    max: [u8; 4],
}

/// 2 枚の画像を比べる。
/// 注意: absdiff の画像は、赤・緑・青の差だけを描き、透明度は 255 に固定する。そのため、透明度だけが変わった画素は absdiff.png では黒のままで、見えない（`max_channel_diff` の 4 つ目、`changed_pixels`、`bbox` では分かる。bbox の画像の赤枠にも入る）。
/// # Errors
/// 台紙の大きさが、画像として作れない（数えられないほど大きい、または上限 `MAX_BYTES` を超える）とき。
pub fn compare(before: &Image, after: &Image) -> Result<Diff, ImageError> {
    // max は、2 つの値の大きいほうを返す（u32 のメソッド）。
    let width = before.width().max(after.width());
    let height = before.height().max(after.height());
    // 画素列を確保する前に、台紙の大きさを確かめる。
    let bytes = ensure_canvas(width, height)?;
    let before_pixels = place(before, width, bytes);
    let after_pixels = place(after, width, bytes);
    let scan = scan(&before_pixels, &after_pixels, width);
    // Option の map は、Some のときだけ、中身を関数（bounds）で変えて包み直す。None はそのまま None。
    let bbox = scan.extent.map(bounds);
    let outlined = outline(&after_pixels, width, bbox);
    let absdiff = absolute_difference(&before_pixels, &after_pixels);

    // 画像を作る Image::new は Result を返す。? で、失敗ならここで関数を抜ける（ImageError がそのまま呼び出し側に渡る）。
    Ok(Diff {
        bbox,
        canvas_height: height,
        canvas_width: width,
        changed_pixels: scan.changed,
        images: DiffImages {
            absdiff: Image::new(width, height, absdiff)?,
            after: Image::new(width, height, after_pixels)?,
            before: Image::new(width, height, before_pixels)?,
            bbox: Image::new(width, height, outlined)?,
        },
        max_channel_diff: scan.max,
    })
}

// 端の 4 つの番号（左・上・右・下）を、範囲（x, y, 幅, 高さ）にする。
fn bounds(extent: [u32; 4]) -> Bounds {
    // [a, b, c, d] = 配列 は、4 つの要素を、それぞれの名前の変数に分けて受け取る書き方（パターン）。
    let [left, top, right, bottom] = extent;

    Bounds {
        height: bottom - top + 1,
        width: right - left + 1,
        x: left,
        y: top,
    }
}

// 台紙の大きさ（幅 × 高さ × 4 バイト）が作れる大きさかを、画素列を確保する前に確かめる。
fn ensure_canvas(width: u32, height: u32) -> Result<usize, ImageError> {
    let bytes = Image::byte_len(width, height)?;
    if bytes > MAX_BYTES {
        return Err(ImageError::TooLarge);
    }
    Ok(bytes)
}

// 画像を、台紙（幅 width、全体で bytes バイト）の左上に置いた画素列にする。画像の外は 0（透明）のまま。
fn place(image: &Image, width: u32, bytes: usize) -> Vec<u8> {
    // vec![値; 個数] は、同じ値を個数だけ並べた Vec を作る。0_u8 は u8 の 0。mut は、あとで書き換える印。
    let mut canvas = vec![0_u8; bytes];
    let canvas_row = row_bytes(width);
    let image_row = row_bytes(image.width());
    // chunks_mut(n) は、n 個ずつの区切りで書き換えられる形に分ける。chunks_exact(n) は、ちょうど n 個ずつ（余りは捨てる）。zip は、2 つの並びを先頭から組にして、短いほうで終わる。
    // 台紙の行と画像の行を、上から順に組にして、画像の行の分だけ写す。画像のほうが低ければ、下の行は 0 のまま。
    for (target, source) in canvas
        .chunks_mut(canvas_row)
        .zip(image.pixels().chunks_exact(image_row))
    {
        // [..n] は先頭から n 個の範囲。copy_from_slice は、長さが同じスライスの中身をそのまま写す。
        target[..image_row].copy_from_slice(source);
    }
    canvas
}

// 1 行のバイト数（幅 × 4）。画像の幅は byte_len を通っているので、usize に入る。
fn row_bytes(width: u32) -> usize {
    // try_from は、入りきらなければ Err を返す変換。map_or(既定値, 関数) は、Ok なら関数で変え、Err なら既定値にする。saturating_mul は、あふれたら最大値で止める掛け算。
    usize::try_from(width).map_or(usize::MAX, |count| count.saturating_mul(4))
}

// 画素列を、1 画素 4 バイトずつの並びとして見る。端の余り（4 バイトに満たない分）は、画像の長さが幅 × 高さ × 4 なので出ない。
fn pixels_of(bytes: &[u8]) -> &[[u8; 4]] {
    // as_chunks::<4>() は、4 バイトずつの塊（[u8; 4]）の並びと余りの組を返す。.0 は、組の 1 つ目（塊の並び）。
    bytes.as_chunks::<4>().0
}

// 画素ごとの差の絶対値の画像。赤・緑・青は差、透明度は 255。
fn absolute_difference(before: &[u8], after: &[u8]) -> Vec<u8> {
    pixels_of(before)
        .iter()
        .zip(pixels_of(after))
        // flat_map は、要素ごとに配列を作り、全部をつなげて 1 本の並びにする。abs_diff は、符号なしの整数の差の絶対値（引き算であふれない）。
        .flat_map(|(left, right)| {
            [
                left[0].abs_diff(right[0]),
                left[1].abs_diff(right[1]),
                left[2].abs_diff(right[2]),
                255,
            ]
        })
        // collect は、並びを Vec にまとめる（戻り値の型から決まる）。
        .collect()
}

// after の画素列に、bbox の外周（1 画素の太さ）を赤で描いた画素列。bbox が無ければ、after のまま。
fn outline(after: &[u8], width: u32, bbox: Option<Bounds>) -> Vec<u8> {
    // to_vec は、借りたスライスを複製して Vec にする。
    let mut pixels = after.to_vec();
    // if let Some(x) = 値 は、値がある（Some）ときだけ、中身を area として取り出して実行する。
    if let Some(area) = bbox {
        let right = area.x + area.width - 1;
        let bottom = area.y + area.height - 1;
        // a..=b は、a から b まで（b を含む）の範囲。
        for x in area.x..=right {
            paint(&mut pixels, width, x, area.y);
            paint(&mut pixels, width, x, bottom);
        }
        for y in area.y..=bottom {
            paint(&mut pixels, width, area.x, y);
            paint(&mut pixels, width, right, y);
        }
    }
    pixels
}

// (x, y) の 1 画素を赤にする。座標は台紙の中。
fn paint(pixels: &mut [u8], width: u32, x: u32, y: u32) {
    let at = (usize::try_from(y).unwrap_or(0) * usize::try_from(width).unwrap_or(0)
        + usize::try_from(x).unwrap_or(0))
        * 4;
    // &mut [u8] は、書き換えられる借り方のスライス。[a..b] で、その一部を取り出して写す。
    pixels[at..at + 4].copy_from_slice(&RED);
}

// 2 つの画素列（同じ長さ）を先頭から画素ごとに比べて、変わった数・端・チャンネルごとの差の最大を数える。
fn scan(before: &[u8], after: &[u8], width: u32) -> Scan {
    let start = Scan {
        changed: 0,
        extent: None,
        max: [0; 4],
    };
    pixels_of(before)
        .iter()
        .zip(pixels_of(after))
        .enumerate()
        // fold(初期値, |積み上げ, 要素| ...) は、要素を順に見て、積み上げた値を次へ渡し、最後の値を返す。(index, (left, right)) は、組の中の組を一度に分けて受け取るパターン。
        .fold(start, |scan, (index, (left, right))| {
            let diff = [
                left[0].abs_diff(right[0]),
                left[1].abs_diff(right[1]),
                left[2].abs_diff(right[2]),
                left[3].abs_diff(right[3]),
            ];
            // [0; 4] は、0 を 4 つ並べた配列。4 つとも 0 なら、この画素は変わっていない。
            if diff == [0; 4] {
                return scan;
            }
            // 画素の番号から、列と行を取り出す。台紙は u32 の幅と高さなので、列と行も u32 に入る。
            let column = u32::try_from(index % usize::try_from(width).unwrap_or(1)).unwrap_or(0);
            let row = u32::try_from(index / usize::try_from(width).unwrap_or(1)).unwrap_or(0);
            // 変わった画素なので、数・端・最大を更新した新しい Scan を返す。
            Scan {
                changed: scan.changed + 1,
                extent: Some(grow(scan.extent, column, row)),
                max: [
                    scan.max[0].max(diff[0]),
                    scan.max[1].max(diff[1]),
                    scan.max[2].max(diff[2]),
                    scan.max[3].max(diff[3]),
                ],
            }
        })
}

// 端を、(column, row) の画素が入るように広げる。まだ端が無ければ、その 1 画素。
fn grow(extent: Option<[u32; 4]>, column: u32, row: u32) -> [u32; 4] {
    // map_or は、None のとき最初の値、Some のとき関数の結果。関数の引数 |[left, top, right, bottom]| は、配列を分けて受け取る。
    extent.map_or([column, row, column, row], |[left, top, right, bottom]| {
        [
            left.min(column),
            top.min(row),
            right.max(column),
            bottom.max(row),
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::{Bounds, compare};
    use crate::image::{Image, ImageError};

    // unwrap は、Err や None のとき落ちる。テストの中だけで使う。
    // 幅 width・高さ height で、全部の画素が同じ色の画像。
    fn flat(width: u32, height: u32, color: [u8; 4]) -> Image {
        let pixels = (0..width * height).flat_map(|_| color).collect();
        Image::new(width, height, pixels).unwrap()
    }

    // 画像の (x, y) の画素を、color に差し替えた画像。
    fn with_pixel(image: &Image, x: u32, y: u32, color: [u8; 4]) -> Image {
        let mut pixels = image.pixels().to_vec();
        let at = ((y * image.width() + x) * 4) as usize;
        pixels[at..at + 4].copy_from_slice(&color);
        Image::new(image.width(), image.height(), pixels).unwrap()
    }

    // 画像の (x, y) の画素の色。
    fn pixel_at(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * image.width() + x) * 4) as usize;
        image.pixels()[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn 同じ画像なら変わった画素は無く_bbox_も無く_差の最大は全部_0() {
        let image = flat(3, 2, [10, 20, 30, 255]);

        let diff = compare(&image, &image).unwrap();

        assert_eq!(diff.changed_pixels, 0);
        assert_eq!(diff.bbox, None);
        assert_eq!(diff.max_channel_diff, [0; 4]);
        assert_eq!(diff.images.bbox, image);
        assert_eq!(diff.images.absdiff.pixels(), &[0, 0, 0, 255].repeat(6));
    }

    #[test]
    fn 画素が離れて2つ変われば_bbox_は両方を含む最小の長方形で_数と最大の差も合う() {
        let before = flat(5, 4, [100, 100, 100, 255]);
        let middle = with_pixel(&before, 1, 1, [110, 100, 100, 255]);
        let after = with_pixel(&middle, 3, 2, [100, 60, 100, 255]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!(diff.changed_pixels, 2);
        assert_eq!(
            diff.bbox,
            Some(Bounds {
                height: 2,
                width: 3,
                x: 1,
                y: 1
            })
        );
        assert_eq!(diff.max_channel_diff, [10, 40, 0, 0]);
    }

    #[test]
    fn 透明度だけの違いも変わった画素として数える() {
        let before = flat(2, 1, [10, 10, 10, 255]);
        let after = with_pixel(&before, 0, 0, [10, 10, 10, 200]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!(diff.changed_pixels, 1);
        assert_eq!(diff.max_channel_diff, [0, 0, 0, 55]);
        assert_eq!(pixel_at(&diff.images.absdiff, 0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn absdiff_は赤緑青が差の絶対値で_透明度は_255_に固定される() {
        let before = flat(1, 1, [200, 10, 90, 255]);
        let after = flat(1, 1, [50, 40, 90, 0]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!(pixel_at(&diff.images.absdiff, 0, 0), [150, 30, 0, 255]);
    }

    #[test]
    fn bbox_の画像は_after_に変わった範囲の外周だけ赤い枠を描く() {
        let before = flat(5, 5, [0, 0, 0, 255]);
        let middle = with_pixel(&before, 1, 1, [9, 9, 9, 255]);
        let after = with_pixel(&middle, 3, 3, [9, 9, 9, 255]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!(
            diff.bbox,
            Some(Bounds {
                height: 3,
                width: 3,
                x: 1,
                y: 1
            })
        );
        assert_eq!(pixel_at(&diff.images.bbox, 1, 1), [255, 0, 0, 255]);
        assert_eq!(pixel_at(&diff.images.bbox, 2, 1), [255, 0, 0, 255]);
        assert_eq!(pixel_at(&diff.images.bbox, 3, 3), [255, 0, 0, 255]);
        assert_eq!(pixel_at(&diff.images.bbox, 2, 2), [0, 0, 0, 255]);
        assert_eq!(pixel_at(&diff.images.bbox, 0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel_at(&diff.images.after, 1, 1), [9, 9, 9, 255]);
    }

    #[test]
    fn 大きさが違えば台紙は幅も高さも大きいほうで_画像の外は透明として比べる() {
        let before = flat(2, 1, [255, 255, 255, 255]);
        let after = flat(3, 2, [255, 255, 255, 255]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!((diff.canvas_width, diff.canvas_height), (3, 2));
        assert_eq!(diff.changed_pixels, 4);
        assert_eq!(
            diff.bbox,
            Some(Bounds {
                height: 2,
                width: 3,
                x: 0,
                y: 0
            })
        );
        assert_eq!(pixel_at(&diff.images.before, 2, 0), [0, 0, 0, 0]);
        assert_eq!(pixel_at(&diff.images.before, 0, 0), [255, 255, 255, 255]);
        assert_eq!(diff.max_channel_diff, [255, 255, 255, 255]);
    }

    #[test]
    fn 画像の外の透明どうしは変わらない() {
        let before = flat(1, 1, [7, 7, 7, 255]);
        let after = with_pixel(&flat(3, 3, [0, 0, 0, 0]), 0, 0, [7, 7, 7, 255]);

        let diff = compare(&before, &after).unwrap();

        assert_eq!(diff.changed_pixels, 0);
        assert_eq!(diff.bbox, None);
    }

    #[test]
    fn 出す四枚の画像は台紙と同じ大きさになる() {
        let before = flat(2, 3, [1, 2, 3, 4]);
        let after = flat(4, 1, [1, 2, 3, 4]);

        let diff = compare(&before, &after).unwrap();

        for image in [
            &diff.images.absdiff,
            &diff.images.after,
            &diff.images.before,
            &diff.images.bbox,
        ] {
            assert_eq!((image.width(), image.height()), (4, 3));
        }
    }

    #[test]
    fn 台紙が大きすぎれば_画素列を確保する前に_too_large_で断る() {
        let wide = Image::new(40_000, 1, vec![0; 160_000]).unwrap();
        let tall = Image::new(1, 40_000, vec![0; 160_000]).unwrap();

        let result = compare(&wide, &tall);

        assert_eq!(result.unwrap_err(), ImageError::TooLarge);
    }
}
