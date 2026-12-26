//! What every tool of the crate does with its specification, arguments and results.

use std::path::Path;

use fl_base::{Abort, Result};
use fl_events::ToolResult;
use fl_ports::ToolSpec;
use serde::de::DeserializeOwned;
use serde_json::Value;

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

pub(crate) fn succeeded(output: String, data: Value) -> ToolResult {
    ToolResult {
        ok: true,
        output,
        data: Some(data),
        ..ToolResult::default()
    }
}

/// Lines of a text without their line ends; a final newline starts one more empty line.
pub(crate) fn split_lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

/// Cancels a child signal when the call is dropped, so its blocking work ends too.
pub(crate) struct Cancel(pub Abort);

impl Cancel {
    pub fn of(signal: &Abort) -> Self {
        Self(signal.child())
    }
}

impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// Why a path cannot be searched, or whether it is a file.
pub(crate) enum Target {
    File,
    Directory,
    Other,
    Missing,
}

pub(crate) fn target(path: &Path) -> Target {
    match std::fs::metadata(path) {
        Ok(info) if info.is_file() => Target::File,
        Ok(info) if info.is_dir() => Target::Directory,
        Ok(_) => Target::Other,
        Err(_) => Target::Missing,
    }
}
