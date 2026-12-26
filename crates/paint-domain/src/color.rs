const ENCODED_KNEE: f32 = 0.04045;
const LINEAR_KNEE: f32 = 0.003_130_8;
const LINEAR_SLOPE: f32 = 12.92;

#[must_use]
pub fn srgb_to_linear(value: u8) -> f32 {
    let encoded = f32::from(value) / 255.0;
    if encoded <= ENCODED_KNEE {
        encoded / LINEAR_SLOPE
    } else {
        libm::powf((encoded + 0.055) / 1.055, 2.4)
    }
}

#[must_use]
pub fn linear_to_srgb(linear: f32) -> u8 {
    let linear = linear.clamp(0.0, 1.0);
    let encoded = if linear <= LINEAR_KNEE {
        linear * LINEAR_SLOPE
    } else {
        1.055 * libm::powf(linear, 1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as u8
}

#[must_use]
pub fn linear_table() -> [f32; 256] {
    std::array::from_fn(|i| srgb_to_linear(i as u8))
}

#[cfg(test)]
mod tests {
    use super::{linear_table, linear_to_srgb, srgb_to_linear};

    #[test]
    fn 黒と白は線形でも0と1() {
        assert!(srgb_to_linear(0).abs() < 1e-9);
        assert!((srgb_to_linear(255) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn 中間の灰色は線形では暗くなる() {
        assert!((srgb_to_linear(128) - 0.2158).abs() < 1e-3);
    }

    #[test]
    fn 暗い部分は直線の式で変わる() {
        assert!((srgb_to_linear(10) - 0.003_035).abs() < 1e-5);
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
