//! An error as crash reports and bundles keep it.

use fl_base::Error;
use fl_base::redact::redact;
use serde::Serialize;
use serde_json::Value;

use crate::classify::classify_failure;
use crate::redact::redact_deep;

/// Name, message and code of a failure, already redacted.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ErrorDetails {
    pub name: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
}

fn clean(text: &str) -> String {
    redact(text).into_owned()
}

/// Details of an error of the core.
pub fn describe_error(error: &Error) -> ErrorDetails {
    let known = classify_failure(error, None);
    ErrorDetails {
        name: known.error_name.unwrap_or_else(|| "Error".to_owned()),
        message: clean(&error.message),
        code: known.error_code.map(|code| clean(&code)),
        stack: None,
    }
}

/// Details of an error read from a file or a message.
pub fn describe_error_value(error: &Value) -> ErrorDetails {
    let Some(record) = error.as_object() else {
        let text = error
            .as_str()
            .map_or_else(|| error.to_string(), str::to_owned);
        return ErrorDetails {
            name: "Error".to_owned(),
            message: clean(&text),
            code: None,
            stack: None,
        };
    };
    let text = |key: &str| record.get(key).and_then(Value::as_str);
    let message = text("message")
        .map(clean)
        .unwrap_or_else(|| clean(&fl_base::json::stringify(&redact_deep(error))));
    let code = match record.get("code") {
        Some(Value::String(code)) => Some(clean(code)),
        Some(Value::Number(code)) => Some(code.to_string()),
        _ => None,
    };
    ErrorDetails {
        name: text("name").map_or_else(|| "Error".to_owned(), clean),
        message,
        code,
        stack: text("stack").map(clean),
    }
}
