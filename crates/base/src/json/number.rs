use serde::{Serialize, Serializer};
use serde_json::value::RawValue;

/// The largest integer that every smaller one also is in an `f64`.
const MAX_SAFE: f64 = 9_007_199_254_740_992.0;

/// Serializes a number the way JavaScript writes it: `1.0` as `1`, `1e21` as `1e+21`, NaN as null.
/// Use it with `#[serde(serialize_with = "fl_base::json::js_f64")]`.
pub fn js_f64<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    let value = *value;
    if !value.is_finite() {
        return serializer.serialize_none();
    }
    if value.fract() == 0.0 && value.abs() <= MAX_SAFE {
        return serializer.serialize_i64(value as i64);
    }
    if (1e-3..1e15).contains(&value.abs()) {
        return serializer.serialize_f64(value);
    }
    // Only the exponent form differs between the two languages.
    match RawValue::from_string(js_number(value)) {
        Ok(raw) => raw.serialize(serializer),
        Err(_) => serializer.serialize_f64(value),
    }
}

/// `js_f64` for an optional number.
pub fn js_f64_opt<S: Serializer>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    match value {
        Some(value) => js_f64(value, serializer),
        None => serializer.serialize_none(),
    }
}

/// A number as JavaScript turns it into text.
pub fn js_number(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    let sign = if value < 0.0 { "-" } else { "" };
    // The shortest digits that read back as the same number, and where the decimal point stands.
    let shortest = serde_json::to_string(&value.abs()).unwrap_or_default();
    let (mantissa, exponent) = shortest.split_once('e').unwrap_or((&shortest, "0"));
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let all = format!("{whole}{fraction}");
    let digits = all.trim_start_matches('0');
    let leading = (all.len() - digits.len()) as i32;
    let point = whole.len() as i32 - leading + exponent.parse::<i32>().unwrap_or(0);
    let digits = digits.trim_end_matches('0');
    let count = digits.len() as i32;
    let body = if count <= point && point <= 21 {
        format!("{digits}{}", "0".repeat((point - count) as usize))
    } else if 0 < point && point <= 21 {
        let (whole, fraction) = digits.split_at(point as usize);
        format!("{whole}.{fraction}")
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", "0".repeat(-point as usize))
    } else {
        let (first, rest) = digits.split_at(1);
        let dot = if rest.is_empty() { "" } else { "." };
        let plus = if point > 0 { "+" } else { "" };
        format!("{first}{dot}{rest}e{plus}{}", point - 1)
    };
    format!("{sign}{body}")
}

/// `value` with exactly `digits` decimals; a tie goes away from zero, as in `toFixed`.
pub fn to_fixed(value: f64, digits: usize) -> String {
    let rounded = format!("{value:.digits$}");
    // A tie is exact in binary, so it shows as a 5 and nothing but zeros in the full expansion.
    let long = format!("{value:.0$}", digits + 40);
    let rest = &long[long.len() - 40..];
    let is_tie = rest.starts_with('5') && rest[1..].bytes().all(|digit| digit == b'0');
    if !is_tie {
        return rounded;
    }
    let step = 10f64.powi(-(digits as i32)) / 4.0;
    format!("{:.digits$}", value + step.copysign(value))
}
