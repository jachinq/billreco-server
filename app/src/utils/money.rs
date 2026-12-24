//! 金额换算：内部统一以「分」（i64）存储和计算，接口层继续使用「元」（f64）

/// 单笔金额 / 余额允许的最大绝对值（分），约 1 万亿元，远离 i64 与 f64 精度边界
const MAX_ABS_CENTS: i64 = 100_000_000_000_000;

/// 元 -> 分。要求为有限数、最多两位小数（容忍浮点表示误差）且不超过上限
pub fn yuan_to_cents(yuan: f64) -> Result<i64, String> {
    if !yuan.is_finite() {
        return Err("Invalid amount".to_string());
    }
    let scaled = yuan * 100.0;
    let cents = scaled.round();
    if (scaled - cents).abs() > 1e-6 {
        return Err("Amount supports at most 2 decimal places".to_string());
    }
    if cents.abs() > MAX_ABS_CENTS as f64 {
        return Err("Amount is too large".to_string());
    }
    Ok(cents as i64)
}

/// 分 -> 元（仅用于接口输出和兼容旧的 REAL 列）
pub fn cents_to_yuan(cents: i64) -> f64 {
    cents as f64 / 100.0
}

/// 历史 REAL 数据 -> 分：直接四舍五入，用于读取旧数据时的兜底
pub fn legacy_yuan_to_cents(yuan: f64) -> i64 {
    (yuan * 100.0).round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_two_decimal_yuan_exactly() {
        assert_eq!(yuan_to_cents(12.34), Ok(1234));
        assert_eq!(yuan_to_cents(-0.01), Ok(-1));
        assert_eq!(yuan_to_cents(0.1 + 0.2), Ok(30));
    }

    #[test]
    fn rejects_more_than_two_decimals_and_non_finite() {
        assert!(yuan_to_cents(1.005).is_err());
        assert!(yuan_to_cents(f64::NAN).is_err());
        assert!(yuan_to_cents(f64::INFINITY).is_err());
        assert!(yuan_to_cents(1e13).is_err());
    }

    #[test]
    fn legacy_float_noise_is_rounded() {
        assert_eq!(legacy_yuan_to_cents(2804.469999999999), 280447);
        assert_eq!(legacy_yuan_to_cents(-34611777.03999996), -3461177704);
    }

    #[test]
    fn cents_back_to_yuan() {
        assert_eq!(cents_to_yuan(280447), 2804.47);
    }
}
