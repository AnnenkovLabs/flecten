//! What a model of Twin answered, read as JSON.

use std::borrow::Cow;

use fl_base::json::{parse_model_json, stringify};
use fl_base::redact::Redactor;
use fl_base::{Error, Result, codes};
use serde_json::Value;

/// Reads an answer. Invalid or cut JSON must never become a saved trait or a verdict.
pub(crate) fn twin_answer(text: &str) -> Result<Value> {
    parse_model_json(text).map_err(|_| {
        Error::new(
            codes::INVALID_JSON,
            "Twin returned invalid JSON. Retry the request; the profile was not changed.",
        )
    })
}

/// Whether nothing in `value` looks like a credential.
pub(crate) fn is_clean(value: &Value, secrets: &[String]) -> bool {
    matches!(
        Redactor::new(secrets).text(&stringify(value)),
        Cow::Borrowed(_)
    )
}

/// `text` without credentials.
pub(crate) fn cleaned(text: &str, secrets: &[String]) -> String {
    Redactor::new(secrets).text(text).into_owned()
}
