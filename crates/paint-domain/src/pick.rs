// paint pick の計算（DESIGN §5）。1 画素の色を、sRGB・線形（Linear）・OKLab の 3 通りで返す。
// OKLab は、人の見た目の差に近い色の表し方（L が明るさ、a が緑↔赤、b が青↔黄）。Björn Ottosson の式（2020）を自分で計算する（外のクレートは使わない）。

use crate::color::srgb_to_linear_f64;
use crate::image::Image;

// 線形 sRGB → LMS（目の 3 種類の細胞の反応）の行列。
// pub(crate) は、同じクレートの中だけに見せる（説明済み）。gradient.rs が、この行列の逆行列を作るために使う。
pub(crate) const TO_LMS: [[f64; 3]; 3] = [
    [0.412_221_470_8, 0.536_332_536_3, 0.051_445_992_9],
    [0.211_903_498_2, 0.680_699_545_1, 0.107_396_956_6],
    [0.088_302_461_9, 0.281_718_837_6, 0.629_978_700_5],
];

// LMS の立方根 → OKLab の行列。
// 上と同じ形。gradient.rs が、逆行列を作るために使う。
pub(crate) const TO_OKLAB: [[f64; 3]; 3] = [
    [0.210_454_255_3, 0.793_617_785_0, -0.004_072_046_8],
    [1.977_998_495_1, -2.428_592_205_0, 0.450_593_709_9],
    [0.025_904_037_1, 0.782_771_766_2, -0.808_675_766_0],
];

// 色を取れなかった理由。座標が画像の外。
#[derive(Debug, Eq, PartialEq)]
pub enum PickError {
    OutsideImage,
}

// 取った色。srgb は保存されている 8 ビットの値（straight alpha の色）、alpha は 0〜255 の透明度。linear と oklab は、その色（透明度は掛けない）から計算した値。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picked {
    pub alpha: u8,
    pub linear: [f64; 3],
    pub oklab: [f64; 3],
    pub srgb: [u8; 3],
}

/// 線形 sRGB（0.0〜1.0）を OKLab（L, a, b）にする。
#[must_use]
pub fn linear_to_oklab(linear: [f64; 3]) -> [f64; 3] {
    // 行列を掛けて LMS にし、立方根（libm::cbrt）を取ってから、もう一度行列を掛ける。
    let lms = TO_LMS.map(|row| libm::cbrt(dot(row, linear)));
    TO_OKLAB.map(|row| dot(row, lms))
}

/// 座標 (x, y) が、幅 width・高さ height の画像の中か確かめる。画素の番号なので、width と height ちょうどは外。画像を読む前に確かめるために、画像なしで呼べるようにしている。
/// # Errors
/// 座標が画像の外のとき。
pub fn check_point(width: u32, height: u32, x: u32, y: u32) -> Result<(), PickError> {
    if x >= width || y >= height {
        return Err(PickError::OutsideImage);
    }
    Ok(())
}

/// 画像の (x, y) の画素の色を取る。座標は画素の番号（左上が (0, 0)）。
/// # Errors
/// 座標が画像の外のとき。
pub fn pick(image: &Image, x: u32, y: u32) -> Result<Picked, PickError> {
    let at = pixel_offset(image, x, y)?;
    let pixel = &image.pixels()[at..at + 4];
    let srgb = [pixel[0], pixel[1], pixel[2]];
    let linear = srgb.map(srgb_to_linear_f64);

    Ok(Picked {
        alpha: pixel[3],
        linear,
        oklab: linear_to_oklab(linear),
        srgb,
    })
}

// 画素 (x, y) の先頭のバイトの位置。画像の外ならエラー。
fn pixel_offset(image: &Image, x: u32, y: u32) -> Result<usize, PickError> {
    check_point(image.width(), image.height(), x, y)?;
    Ok((y as usize * image.width() as usize + x as usize) * 4)
}

// 3 つの数の内積（掛けて足す）。
// pub(crate) は、同じクレートの中だけに見せる。gradient.rs が OKLab から戻すときにも使う。
pub(crate) fn dot(row: [f64; 3], values: [f64; 3]) -> f64 {
    row[0] * values[0] + row[1] * values[1] + row[2] * values[2]
}

#[cfg(test)]
mod tests {
    use super::{PickError, check_point, linear_to_oklab, pick};
    use crate::image::Image;

    // 2×2 画素。(0,0) 赤、(1,0) 緑、(0,1) 青、(1,1) 半透明の灰色。
    fn image() -> Image {
        let pixels = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 128, 128, 128, 100,
        ];
        Image::new(2, 2, pixels).unwrap_or_else(|e| panic!("画像を作れない: {e:?}"))
    }

    fn near(actual: [f64; 3], expected: [f64; 3], tolerance: f64) -> bool {
        actual
            .iter()
            .zip(expected)
            .all(|(a, e)| (a - e).abs() < tolerance)
    }

    #[test]
    fn 白は明るさ1で色みが無い() {
        let lab = linear_to_oklab([1.0, 1.0, 1.0]);

        assert!(near(lab, [1.0, 0.0, 0.0], 1e-6));
    }

    #[test]
    fn 黒はすべて0() {
        assert!(near(
            linear_to_oklab([0.0, 0.0, 0.0]),
            [0.0, 0.0, 0.0],
            1e-12
        ));
    }

    #[test]
    // 参考値は、OKLab の作者（Björn Ottosson）の公開している値（赤・緑・青の純色）。
    fn 赤緑青の純色は公開されている値と合う() {
        assert!(near(
            linear_to_oklab([1.0, 0.0, 0.0]),
            [0.627_955, 0.224_863, 0.125_846],
            1e-5
        ));
        assert!(near(
            linear_to_oklab([0.0, 1.0, 0.0]),
            [0.866_440, -0.233_888, 0.179_498],
            1e-5
        ));
        assert!(near(
            linear_to_oklab([0.0, 0.0, 1.0]),
            [0.452_014, -0.032_457, -0.311_528],
            1e-5
        ));
    }

    #[test]
    fn 灰色は色みが0に近く明るさは線形の立方根になる() {
        // 灰色（r=g=b=v）の OKLab の L は v の立方根（行列の各行の合計がほぼ 1 のため）。
        let lab = linear_to_oklab([0.125, 0.125, 0.125]);

        assert!((lab[0] - 0.5).abs() < 1e-6);
        assert!(lab[1].abs() < 1e-6 && lab[2].abs() < 1e-6);
    }

    #[test]
    fn 指定した座標の画素の3通りの値を返す() {
        let green = pick(&image(), 1, 0).unwrap_or_else(|e| panic!("{e:?}"));
        let blue = pick(&image(), 0, 1).unwrap_or_else(|e| panic!("{e:?}"));

        assert_eq!(green.srgb, [0, 255, 0]);
        assert_eq!(green.linear, [0.0, 1.0, 0.0]);
        assert!(near(green.oklab, [0.866_440, -0.233_888, 0.179_498], 1e-5));
        assert_eq!(blue.srgb, [0, 0, 255]);
    }

    #[test]
    fn 透明度は色に掛けず別に返す() {
        let gray = pick(&image(), 1, 1).unwrap_or_else(|e| panic!("{e:?}"));

        // 灰色 128 の線形は約 0.2158。透明度 100 を掛けた値ではない。
        assert_eq!((gray.srgb, gray.alpha), ([128, 128, 128], 100));
        assert!(near(gray.linear, [0.215_860_5; 3], 1e-6));
    }

    #[test]
    fn 画像の外の座標は断る() {
        for (x, y) in [(2, 0), (0, 2), (2, 2), (u32::MAX, 0), (0, u32::MAX)] {
            assert_eq!(pick(&image(), x, y), Err(PickError::OutsideImage));
        }
    }

    #[test]
    fn 画像なしでも座標が中か外かを確かめられる() {
        assert_eq!(check_point(4, 3, 3, 2), Ok(()));
        assert_eq!(check_point(4, 3, 4, 0), Err(PickError::OutsideImage));
        assert_eq!(check_point(4, 3, 0, 3), Err(PickError::OutsideImage));
    }

    #[test]
    fn 画像の端の画素は取れる() {
        assert!(pick(&image(), 1, 1).is_ok());
        assert!(pick(&image(), 0, 0).is_ok());
    }
}
