//! Answers that a model can correct itself. Protocol mismatches, refusals and request errors are
//! not among them.

use fl_base::json::{JsonObject, parse_tool_args, unwrap_tool_object};
use fl_base::{Error, Result};
use fl_events::provider::ResponseStatus;
use fl_proto::str_enum;
use serde_json::Value;

use crate::error::{FailureKind, Origin, ProviderError};

str_enum!(
    /// What is wrong with the text or the calls that a model wrote.
    OutputIssue {
        UnknownToolCall = "unknown_tool_call",
        IncompleteToolCall = "incomplete_tool_call",
        IncompleteToolArguments = "incomplete_tool_arguments",
        MissingToolCall = "missing_tool_call",
        DuplicateToolCallId = "duplicate_tool_call_id",
        ReasoningOnly = "reasoning_only",
        EmptyCompletion = "empty_completion",
        EmptyBody = "empty_body",
        MalformedJson = "malformed_json",
        InvalidChunk = "invalid_chunk",
        MissingTerminal = "missing_terminal",
    }
);

/// The error for an unusable answer; without a message it names the issue.
pub fn output_error(issue: OutputIssue, message: Option<String>) -> Error {
    let message = message.unwrap_or_else(|| format!("Invalid model response: {}", issue.as_str()));
    ProviderError::new(Origin::Output(issue)).error(message)
}

/// The arguments of a tool call as an object. Cut-off arguments are an error: a part of a call is
/// not safe to run.
pub fn tool_argument_object(value: Value) -> Result<JsonObject> {
    match unwrap_tool_object(parse_tool_args(value, false)) {
        Value::Object(arguments) => Ok(arguments),
        _ => Err(output_error(OutputIssue::IncompleteToolArguments, None)),
    }
}

/// The issue behind an error, when the model wrote something unusable. Nothing for failures of the
/// provider or of the request.
pub fn output_issue(error: &Error) -> Option<OutputIssue> {
    let detail = ProviderError::of(error)?;
    match detail.origin {
        Origin::Output(issue) => return Some(issue),
        Origin::Response(_) | Origin::Failover(FailureKind::Invalid) => {}
        _ => return None,
    }
    let response = detail.response.as_ref()?;
    let is_provider_failure =
        detail.provider_code.is_some() || detail.status.is_some() || detail.limit_kind.is_some();
    if is_provider_failure
        || response.status != ResponseStatus::Failed
        || response.requested == Some(false)
    {
        return None;
    }
    OutputIssue::ALL
        .iter()
        .copied()
        .find(|issue| issue.as_str() == response.outcome)
}
