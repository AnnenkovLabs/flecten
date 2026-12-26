//! The result of a script as the model reads it.

use fl_base::json::{stringify, stringify_pretty};
use fl_base::{strings, utf16};
use fl_events::ToolResult;
use fl_text::{fold_command_output, smart_excerpt_command_output};
use serde_json::{Value, json};

use super::exchange::Told;
use crate::support::{failed, succeeded};

const MAX_OUTPUT_BYTES: usize = 24_576;
const MAX_OUTPUT_LINES: usize = 500;
/// A longer value stays on one line.
const MAX_PRETTY_CHARS: usize = 2_048;

/// A script after its end.
pub(super) struct Finished {
    pub told: Told,
    /// What it wrote to standard error, with the lines of the code of the model.
    pub errors: String,
    pub exit_code: Option<i32>,
    /// Why it was stopped, when it did not end by itself.
    pub stopped: Option<String>,
    pub edited: Vec<String>,
}

impl Finished {
    pub fn report(self) -> ToolResult {
        let failed_exit = self.exit_code != Some(0);
        let mut parts = Vec::new();
        let printed = self.told.lines.join("\n");
        let printed = printed.trim_end_matches(strings::is_space);
        if !printed.is_empty() {
            parts.push(printed.to_owned());
        }
        parts.extend(self.told.value.as_ref().map(|value| shown(value.as_ref())));
        if !self.errors.is_empty() {
            parts.push(format!("stderr:\n{}", self.errors));
        }
        let folded = fold_command_output(&parts.join("\n"), failed_exit);
        let output = smart_excerpt_command_output(&folded, MAX_OUTPUT_BYTES, MAX_OUTPUT_LINES).text;

        let mut data = json!({ "kind": "batch_exec", "edited": self.edited });
        let exited = || {
            let code = self
                .exit_code
                .map_or_else(|| "null".to_owned(), |code| code.to_string());
            let said = (!self.errors.is_empty()).then(|| self.errors.clone());
            said.unwrap_or_else(|| format!("batch_exec exited with code {code}."))
        };
        let error = self
            .stopped
            .or(self.told.error)
            .or_else(|| failed_exit.then(exited));
        let Some(mut error) = error else {
            if let Some(Some(value)) = self.told.value {
                data["value"] = value;
            }
            return succeeded(output, data);
        };
        if !self.edited.is_empty() {
            let edited = self.edited.join(", ");
            error = format!("{error} (already edited before failure: {edited})");
        }
        ToolResult {
            output,
            data: (!self.edited.is_empty()).then_some(data),
            ..failed(error)
        }
    }
}

fn shown(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(value) => {
            let compact = stringify(value);
            if utf16::len(&compact) > MAX_PRETTY_CHARS {
                compact
            } else {
                stringify_pretty(value)
            }
        }
    }
}
