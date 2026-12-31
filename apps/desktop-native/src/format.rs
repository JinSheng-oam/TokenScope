use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CurrencyCode {
    Usd,
    Cny,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayCurrency {
    pub code: CurrencyCode,
    pub rate_millionths: u64,
    pub decimal_places: u8,
}

impl DisplayCurrency {
    pub const USD: Self = Self {
        code: CurrencyCode::Usd,
        rate_millionths: 1_000_000,
        decimal_places: 2,
    };

    pub const DEFAULT_CNY_RATE_MILLIONTHS: u64 = 7_250_000;

    pub fn is_valid(&self) -> bool {
        (1..=1_000_000_000).contains(&self.rate_millionths) && self.decimal_places <= 6
    }

    pub fn symbol(self) -> &'static str {
        match self.code {
            CurrencyCode::Usd => "$",
            CurrencyCode::Cny => "¥",
        }
    }
}

impl Default for DisplayCurrency {
    fn default() -> Self {
        Self::USD
    }
}

pub fn format_number(value: u64) -> String {
    group_digits(value as u128)
}

fn group_digits(value: u128) -> String {
    let digits = value.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    let first = digits.len() % 3;
    if first > 0 {
        grouped.push_str(&digits[..first]);
    }
    for chunk in digits.as_bytes()[first..].chunks(3) {
        if !grouped.is_empty() {
            grouped.push(',');
        }
        grouped.push_str(std::str::from_utf8(chunk).unwrap_or_default());
    }
    grouped
}

pub fn format_compact_tokens(value: u64) -> String {
    const UNITS: &[(u64, &str)] = &[
        (1_000_000_000_000, "T"),
        (1_000_000_000, "B"),
        (1_000_000, "M"),
        (1_000, "K"),
    ];
    for &(unit, suffix) in UNITS {
        if value >= unit {
            let tenths = ((value as u128) * 10 + (unit as u128) / 2) / unit as u128;
            return format!("{}.{}{suffix}", tenths / 10, tenths % 10);
        }
    }
    value.to_string()
}

pub fn format_adaptive_tokens(value: u64) -> String {
    const UNITS: &[(u64, &str)] = &[
        (1_000_000_000_000, "T"),
        (1_000_000_000, "B"),
        (1_000_000, "M"),
        (1_000, "K"),
    ];
    for &(unit, suffix) in UNITS {
        if value >= unit {
            let preferred_decimals =
                usize::from(matches!(suffix, "B" | "T") && value < unit.saturating_mul(10)) + 1;
            let scaled = value as u128 * 10_u128.pow(preferred_decimals as u32);
            let rounded = (scaled + unit as u128 / 2) / unit as u128;
            let scale = 10_u128.pow(preferred_decimals as u32);
            return format!(
                "{}{suffix}",
                trim_decimal(rounded, preferred_decimals, scale)
            );
        }
    }
    value.to_string()
}

fn trim_decimal(scaled: u128, decimal_places: usize, scale: u128) -> String {
    let whole = scaled / scale;
    let fraction = format!("{:0width$}", scaled % scale, width = decimal_places);
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        whole.to_string()
    } else {
        format!("{whole}.{fraction}")
    }
}

pub fn format_millions_tokens(value: u64) -> String {
    let tenths = (value as u128 + 50_000) / 100_000;
    format!("{}.{}M", tenths / 10, tenths % 10)
}

pub fn format_cost(micro_usd: Option<i64>, display: DisplayCurrency) -> String {
    let Some(micro_usd) = micro_usd else {
        return "暂无价格数据".to_owned();
    };
    format_cost_i128(i128::from(micro_usd), display)
}

pub fn format_cost_i128(micro_usd: i128, display: DisplayCurrency) -> String {
    if !display.is_valid() {
        return "币种设置无效".to_owned();
    }

    let negative = micro_usd < 0;
    let absolute_micro_usd = micro_usd.abs();
    let converted_micro =
        (absolute_micro_usd * i128::from(display.rate_millionths) + 500_000) / 1_000_000;
    let scale = 10_i128.pow(u32::from(display.decimal_places));
    let rounded_units = (converted_micro * scale + 500_000) / 1_000_000;
    let sign = if negative { "-" } else { "" };

    if absolute_micro_usd > 0 && rounded_units == 0 {
        return format!(
            "< {sign}{}{}",
            display.symbol(),
            fixed_amount(1, display.decimal_places)
        );
    }

    format!(
        "{sign}{}{}",
        display.symbol(),
        fixed_amount(rounded_units, display.decimal_places)
    )
}

fn fixed_amount(scaled: i128, decimal_places: u8) -> String {
    let scale = 10_i128.pow(u32::from(decimal_places));
    let whole = scaled / scale;
    let fraction = scaled % scale;
    let mut result = group_digits(whole as u128);
    if decimal_places > 0 {
        result.push('.');
        result.push_str(&format!(
            "{fraction:0width$}",
            width = usize::from(decimal_places)
        ));
    }
    result
}

pub fn format_basis_points(remaining_basis_points: Option<u16>) -> String {
    match remaining_basis_points {
        None => "未知".to_owned(),
        Some(value) => format!("{}.{}%", value / 100, (value % 100) / 10),
    }
}

pub fn format_ratio(ratio: Option<f64>) -> String {
    match ratio {
        Some(value) if value.is_finite() => format!("{:.1}%", value * 100.0),
        _ => "—".to_owned(),
    }
}

pub fn format_tool_label(tool_id: &str) -> &str {
    match tool_id {
        "codex" => "Codex",
        "claude" => "Claude",
        "antigravity" => "Antigravity",
        "pi" => "Pi Agent",
        "deepseek-harness" => "DeepSeek Harness",
        other => other,
    }
}

pub fn format_relative_time(timestamp_ms: Option<i64>, now_ms: i64) -> String {
    let Some(timestamp_ms) = timestamp_ms else {
        return "从未采集".to_owned();
    };
    let diff = now_ms.saturating_sub(timestamp_ms).max(0);
    if diff < 60_000 {
        "刚刚".to_owned()
    } else if diff < 3_600_000 {
        format!("{} 分钟前", diff / 60_000)
    } else if diff < 86_400_000 {
        format!("{} 小时前", diff / 3_600_000)
    } else {
        format!("{} 天前", diff / 86_400_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_and_compact_64_bit_totals_do_not_overflow() {
        let value = 26_037_356_148;
        assert_eq!(format_number(value), "26,037,356,148");
        assert_eq!(format_compact_tokens(value), "26.0B");
        assert_eq!(format_adaptive_tokens(value), "26B");
        assert_eq!(format_adaptive_tokens(1_311_000_000), "1.31B");
        assert_eq!(format_adaptive_tokens(27_740_000_000), "27.7B");
        assert_eq!(format_millions_tokens(2_213_200_000), "2213.2M");
    }

    #[test]
    fn zero_cost_is_not_missing_price() {
        assert_eq!(format_cost(Some(0), DisplayCurrency::USD), "$0.00");
        assert_eq!(format_cost(None, DisplayCurrency::USD), "暂无价格数据");
        assert_eq!(format_cost(Some(1), DisplayCurrency::USD), "< $0.01");
    }

    #[test]
    fn currency_conversion_stays_integer_based() {
        let cny = DisplayCurrency {
            code: CurrencyCode::Cny,
            rate_millionths: DisplayCurrency::DEFAULT_CNY_RATE_MILLIONTHS,
            decimal_places: 2,
        };
        assert_eq!(format_cost(Some(1_250_000), cny), "¥9.06");
        assert_eq!(format_basis_points(Some(8_000)), "80.0%");
        assert_eq!(format_basis_points(None), "未知");
    }
}
