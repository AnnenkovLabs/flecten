//! Results the executor makes or extends itself.

use fl_base::json::JsonObject;
use fl_base::markdown::markdown_data;
use fl_events::ToolResult;
use fl_events::hooks::HookOutcome;
use serde_json::{Value, json};

/// What refused a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    Permission,
    Sandbox,
}

pub(crate) fn failed(error: impl Into<String>) -> ToolResult {
    ToolResult {
        error: Some(error.into()),
        ..ToolResult::default()
    }
}

pub(crate) fn failed_with(error: impl Into<String>, data: Value) -> ToolResult {
    ToolResult {
        data: Some(data),
        ..failed(error)
    }
}

pub(crate) fn denied(reason: impl Into<String>) -> ToolResult {
    refused(reason, Refusal::Permission)
}

pub(crate) fn refused(reason: impl Into<String>, by: Refusal) -> ToolResult {
    let kind = match by {
        Refusal::Permission => "permission",
        Refusal::Sandbox => "sandbox",
    };
    failed_with(reason, json!({ "kind": kind }))
}

/// The result of a call that never started because the user stopped the run.
pub(crate) fn stopped() -> ToolResult {
    failed_with(
        "Run stopped by the user before this call started.",
        json!({ "errorKind": "aborted", "aborted": true }),
    )
}

/// The result of a call that the user cancelled, whatever it still gave back.
pub(crate) fn cancelled(mut result: ToolResult) -> ToolResult {
    let mut data = data_fields(result.data.take());
    data.insert("errorKind".into(), "aborted".into());
    data.insert("cancelled".into(), true.into());
    ToolResult {
        ok: false,
        error: Some(
            "User canceled this tool call; the process was stopped. Do not retry it without a new reason."
                .into(),
        ),
        data: Some(data.into()),
        ..result
    }
}

/// The fields of the data of a result, without data that is no object.
pub(crate) fn data_fields(data: Option<Value>) -> JsonObject {
    match data {
        Some(Value::Object(fields)) => fields,
        _ => JsonObject::new(),
    }
}

pub(crate) fn add_notice(result: &mut ToolResult, notice: &str) {
    match &mut result.notice {
        Some(known) if !known.is_empty() => {
            known.push_str("\n\n");
            known.push_str(notice);
        }
        empty => *empty = Some(notice.into()),
    }
}

/// Puts what hooks said for the model after the output.
pub(crate) fn add_hook_context(result: &mut ToolResult, outcome: &HookOutcome) {
    for text in &outcome.context {
        if !result.output.is_empty() {
            result.output.push_str("\n\n");
        }
        let source = [("Source", Some("configured hook".to_owned()))];
        result
            .output
            .push_str(&markdown_data("Hook context", &source, text));
    }
}
