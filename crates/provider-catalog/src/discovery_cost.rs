//! Prices as model lists state them, per million tokens.

use fl_base::json::JsonObject;
use fl_config::ModelCost;
use serde_json::Value;

fn numeric(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
    .filter(|number: &f64| number.is_finite())
}

pub(crate) fn cost_from_api(raw: &JsonObject) -> Option<ModelCost> {
    let cost = raw.get("cost").and_then(Value::as_object);
    let pricing = raw.get("pricing").and_then(Value::as_object);
    let price = if let Some(cost) = cost {
        let either =
            |a: &str, b: &str| numeric(cost.get(a).filter(|v| !v.is_null()).or(cost.get(b)));
        ModelCost {
            input: numeric(cost.get("input"))?,
            output: numeric(cost.get("output"))?,
            cache_read: either("cache_read", "cacheRead"),
            cache_write: either("cache_write", "cacheWrite"),
            tiers: Vec::new(),
        }
    } else {
        let pricing = pricing?;
        let either = |a: &str, b: &str| pricing.get(a).filter(|v| !v.is_null()).or(pricing.get(b));
        // A tiny positive number is a price per token; the settings hold prices per million.
        let per_million = |value: Option<&Value>| {
            numeric(value).map(|v| if v > 0.0 && v < 0.001 { v * 1e6 } else { v })
        };
        let price = |million: (&str, &str), token: (&str, &str)| {
            numeric(either(million.0, million.1)).or_else(|| per_million(either(token.0, token.1)))
        };
        ModelCost {
            input: price(
                ("price_input_per_1m_usd", "input_per_1m"),
                ("prompt", "input"),
            )?,
            output: price(
                ("price_output_per_1m_usd", "output_per_1m"),
                ("completion", "output"),
            )?,
            cache_read: price(
                ("price_cache_read_per_1m_usd", "cache_read_per_1m"),
                ("input_cache_read", "cache_read"),
            ),
            cache_write: price(
                ("price_cache_write_per_1m_usd", "cache_write_per_1m"),
                ("input_cache_write", "cache_write"),
            ),
            tiers: Vec::new(),
        }
    };
    // Relays write -1 for a price that varies, which is no price.
    let parts = [
        Some(price.input),
        Some(price.output),
        price.cache_read,
        price.cache_write,
    ];
    parts.iter().flatten().all(|v| *v >= 0.0).then_some(price)
}
