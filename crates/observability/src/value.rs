use serde_json::Value;

/// A number as JSON writes it: whole values without a fraction.
pub(crate) fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9e15 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

/// Milliseconds rounded to a whole number, never below zero.
pub(crate) fn whole_ms(value: f64) -> Value {
    Value::from(value.max(0.0).round() as i64)
}

/// Rounded to `digits` decimals.
pub(crate) fn rounded(value: f64, digits: usize) -> Value {
    number(
        fl_base::json::to_fixed(value, digits)
            .parse()
            .unwrap_or(0.0),
    )
}

/// Adds the fields of `more` that have a value to `into`.
pub(crate) fn merge(into: &mut Value, more: Value) {
    if let (Value::Object(into), Value::Object(more)) = (into, more) {
        into.extend(more.into_iter().filter(|(_, value)| !value.is_null()));
    }
}
