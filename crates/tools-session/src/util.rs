//! Shorthands the tools share.

use fl_base::Result;
use fl_events::ToolResult;
use fl_ports::ToolSpec;
use serde_json::Value;

/// A schema embedded from `schemas/tools`.
pub(crate) fn spec(text: &str) -> ToolSpec {
    #[allow(clippy::expect_used)]
    ToolSpec::parse(text).expect("embedded tool schema")
}

pub(crate) fn fail(error: impl Into<String>) -> ToolResult {
    ToolResult {
        error: Some(error.into()),
        ..ToolResult::default()
    }
}

pub(crate) fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

/// A whole number, also when the model wrote it as `5.0`.
pub(crate) fn int(args: &Value, key: &str) -> Option<u64> {
    let value = args.get(key)?.as_f64()?;
    (value >= 0.0 && value.fract() == 0.0).then_some(value as u64)
}

pub(crate) fn flag(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

pub(crate) fn done(result: ToolResult) -> fl_base::BoxFuture<'static, Result<ToolResult>> {
    Box::pin(async move { Ok(result) })
}
