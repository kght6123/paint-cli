// sRGB（画面に出す色の表し方、0〜255 の整数）と、線形（光の量に比例する値、0.0〜1.0）の変換。
// 画像を混ぜる（拡大・縮小する）ときは、光の量に比例する線形の値で足し引きしないと、暗い方に偏る。だから、混ぜる前に線形へ、混ぜたあとに sRGB へ戻す。
// 計算の関数は std ではなく libm を使う（clippy.toml で std の f32 の関数は禁止している。環境でずれないようにするため）。

// 暗い部分は直線、明るい部分はべき乗で、sRGB は決められている。この境目と傾きは sRGB の規格の値。
// const は、プログラムの間ずっと変わらない値。f32 は 32 ビットの小数。1_000 のような _ は、桁を読みやすくするための区切りで、値は変わらない。
const ENCODED_KNEE: f64 = 0.04045;
const LINEAR_SLOPE: f64 = 12.92;
// 画像を混ぜる f32 版の値。上の f64 と同じ値を、型の変換（as f32）を使わずに、別の定数として持つ（値を変えないので、view の固定値のテストは変わらない）。
const ENCODED_KNEE_F32: f32 = 0.04045;
const LINEAR_KNEE_F32: f32 = 0.003_130_8;
const LINEAR_SLOPE_F32: f32 = 12.92;

/// sRGB の 0〜255 を、線形の 0.0〜1.0 にする。
#[must_use]
pub fn srgb_to_linear(value: u8) -> f32 {
    // f32::from は、小さい整数（u8）を小数（f32）に広げる。255 で割って 0.0〜1.0 にする。
    let encoded = f32::from(value) / 255.0;
    if encoded <= ENCODED_KNEE_F32 {
        encoded / LINEAR_SLOPE_F32
    } else {
        // libm::powf(底, 指数) は、べき乗（底の指数乗）を計算する。
        libm::powf((encoded + 0.055) / 1.055, 2.4)
    }
}

/// sRGB の 0〜255 を、線形の 0.0〜1.0 にする（f64 版）。pick のように、1 画素の値を精度よく返したいときに使う。
// 画像を混ぜる f32 版（srgb_to_linear）とは別に持つ。f32 版の結果は、view の固定値のテストが決めているので、共通にして変えない。
#[must_use]
pub fn srgb_to_linear_f64(value: u8) -> f64 {
    let encoded = f64::from(value) / 255.0;
    if encoded <= ENCODED_KNEE {
        encoded / LINEAR_SLOPE
    } else {
        libm::pow((encoded + 0.055) / 1.055, 2.4)
    }
}

/// 線形の値を、sRGB の 0〜255 にする。範囲の外（混ぜた結果のはみ出し）は 0.0〜1.0 に収めてから変える。
#[must_use]
pub fn linear_to_srgb(linear: f32) -> u8 {
    // clamp(下限, 上限) は、範囲の外の値を端に寄せる。
    let linear = linear.clamp(0.0, 1.0);
    let encoded = if linear <= LINEAR_KNEE_F32 {
        linear * LINEAR_SLOPE_F32
    } else {
        1.055 * libm::powf(linear, 1.0 / 2.4) - 0.055
    };
    // round() は四捨五入。as u8 は、小数を 0〜255 の整数に変える型の変換（範囲の外は端に寄る）。
    (encoded * 255.0).round() as u8
}

/// 0〜255 のすべての値について、線形の値を前もって計算した表。画素ごとに powf を呼ばずに、表を引くために使う。
#[must_use]
pub fn linear_table() -> [f32; 256] {
    // [f32; 256] は、f32 を 256 個並べた配列（長さが型に入っている）。from_fn は、番号（0〜255）から値を作って配列にする。
    // |i| は引数 i を受け取るクロージャ。i は usize なので、as u8 で 0〜255 の整数にする。
    std::array::from_fn(|i| srgb_to_linear(i as u8))
}

/// 補間した線形・premultiplied の 4 値（赤・緑・青・透明度）を、読んだ画素の最小〜最大に収める（R・G・B・A ごと）。双三次や Lanczos は、くっきりした境目で行きすぎるので、元の絵にない濃い色や明るい色が出ないようにする。`clone` と `patch --from external` が使う。
#[must_use]
pub fn clamp_to_read(value: [f64; 4], low: [f64; 4], high: [f64; 4]) -> [f64; 4] {
    [0, 1, 2, 3].map(|c| value[c].clamp(low[c], high[c]))
}

#[cfg(test)]
mod tests {
    use super::{clamp_to_read, linear_table, linear_to_srgb, srgb_to_linear, srgb_to_linear_f64};

    #[test]
    fn 読んだ画素の最小から最大の外の値は収まり中の値は変わらない() {
        let low = [0.1, 0.2, 0.3, 0.4];
        let high = [0.5, 0.6, 0.7, 0.8];

        // 赤は下の外、緑は上の外、青は中、透明度は上ちょうど。
        let clamped = clamp_to_read([0.0, 0.9, 0.5, 0.8], low, high);

        assert_eq!(clamped, [0.1, 0.6, 0.5, 0.8]);
    }

    #[test]
    fn 黒と白は線形でも0と1() {
        assert!(srgb_to_linear(0).abs() < 1e-9);
        assert!((srgb_to_linear(255) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn 中間の灰色は線形では暗くなる() {
        // sRGB の 128 は、光の量では約 0.2158（規格の表の値）。
        assert!((srgb_to_linear(128) - 0.2158).abs() < 1e-3);
    }

    #[test]
    fn 暗い部分は直線の式で変わる() {
        // 10 は境目（0.04045 は約 10.3）より下。10/255/12.92 ≒ 0.003035。
        assert!((srgb_to_linear(10) - 0.003_035).abs() < 1e-5);
    }

    #[test]
    fn f64_版は_f32_版と同じ値になる() {
        for value in 0..=255_u8 {
            assert!((srgb_to_linear_f64(value) - f64::from(srgb_to_linear(value))).abs() < 1e-6);
        }
        assert!((srgb_to_linear_f64(128) - 0.215_860_5).abs() < 1e-6);
    }

    #[test]
    fn 全部の値が往復で元に戻る() {
        for value in 0..=255_u8 {
            assert_eq!(linear_to_srgb(srgb_to_linear(value)), value);
        }
    }

    #[test]
    fn 範囲の外の線形の値は0と255に収まる() {
        assert_eq!(linear_to_srgb(-0.5), 0);
        assert_eq!(linear_to_srgb(1.7), 255);
    }

    #[test]
    fn 表は一つずつ計算した値と同じ() {
        let table = linear_table();

        for value in 0..=255_u8 {
            assert!((table[usize::from(value)] - srgb_to_linear(value)).abs() < f32::EPSILON);
        }
    }
}
