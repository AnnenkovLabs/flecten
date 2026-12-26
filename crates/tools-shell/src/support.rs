//! What every tool of the crate does with its specification, arguments and results.

use std::sync::Arc;
use std::time::Duration;

use fl_base::Result;
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{ArgumentIssue, ArgumentStep, TextSink, ToolContext, ToolSpec};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// A tool gets this much longer than the work it waits for, so that its own answer comes first.
pub(crate) const ANSWER_GRACE: Duration = Duration::from_secs(10);

pub(crate) fn spec(text: &str) -> ToolSpec {
    // The schemas ship with the program; a broken one is found by the tests.
    ToolSpec::parse(text).unwrap_or_else(|error| panic!("Invalid tool schema: {error}"))
}

pub(crate) fn arguments<T: DeserializeOwned>(value: Value) -> Result<T> {
    Ok(fl_base::json::read(value)?)
}

pub(crate) fn failed(error: impl Into<String>) -> ToolResult {
    ToolResult {
        ok: false,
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

pub(crate) fn succeeded(output: String, data: Value) -> ToolResult {
    ToolResult {
        ok: true,
        output,
        data: Some(data),
        ..ToolResult::default()
    }
}

/// The result with `value` under `key` of its data.
pub(crate) fn with_data(mut result: ToolResult, key: &str, value: Value) -> ToolResult {
    let mut data = match result.data.take() {
        Some(Value::Object(data)) => data,
        _ => Map::new(),
    };
    data.insert(key.to_owned(), value);
    result.data = Some(Value::Object(data));
    result
}

pub(crate) fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

pub(crate) fn is_blank(text: Option<&str>) -> bool {
    text.is_none_or(|text| fl_base::strings::trim(text).is_empty())
}

/// A problem with the argument `key`, or with all of them when it is empty.
pub(crate) fn issue(key: &str, message: impl Into<String>) -> ArgumentIssue {
    let step = (!key.is_empty()).then(|| ArgumentStep::Key(key.to_owned()));
    ArgumentIssue {
        path: step.into_iter().collect(),
        message: message.into(),
        unknown_keys: Vec::new(),
    }
}

/// The arguments when nothing is wrong with them.
pub(crate) fn unless(
    issues: Vec<ArgumentIssue>,
    args: Value,
) -> std::result::Result<Value, Vec<ArgumentIssue>> {
    if issues.is_empty() {
        Ok(args)
    } else {
        Err(issues)
    }
}

/// The time an argument in milliseconds stands for.
pub(crate) fn milliseconds(args: &Value, key: &str) -> Option<Duration> {
    args.get(key)
        .and_then(Value::as_u64)
        .map(Duration::from_millis)
}

/// How long a wait for a job may take.
pub(crate) fn job_wait(args: &Value, context: &ToolContext) -> Duration {
    const LONGEST: Duration = Duration::from_secs(30 * 60);
    let settings = || {
        context
            .terminals
            .as_ref()
            .map(|all| all.settings().job_wait)
    };
    milliseconds(args, "timeoutMs")
        .or_else(settings)
        .unwrap_or(LONGEST)
        + ANSWER_GRACE
}

pub(crate) fn shell_provenance(reference: String) -> Provenance {
    Provenance {
        source: UntrustedSource::Shell,
        reference: Some(reference),
    }
}

/// Where the output of a running call is shown.
pub(crate) fn output_sink(context: &ToolContext) -> Option<TextSink> {
    let progress = context.progress.clone()?;
    Some(Arc::new(move |text: &str| progress.output(text)))
}
