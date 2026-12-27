//! A tool call of the model and what came of it.

use fl_base::json::js_f64_opt;
use fl_base::strings::trim;
use fl_proto::check::{ensure, some};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::attachment::{AttachmentReference, check_attachments};
use crate::number::opt_count;

/// One call the model made. `args` is whatever it sent, checked by the tool itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub args: Value,
    /// Opaque provider data that has to go back with the call.
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub extra_content: Option<Value>,
}

str_enum!(
    /// Where tool output came from when the outside world wrote it.
    UntrustedSource { File = "file", Web = "web", Mcp = "mcp", Shell = "shell" }
);

/// Origin of untrusted output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    pub source: UntrustedSource,
    /// Path, URL, server/tool or command the data came from, as shown to the model.
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
}

/// What a tool call gave back.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResult {
    pub ok: bool,
    /// Data the tool produced. With `provenance` the model receives it wrapped as untrusted data.
    pub output: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Tool or harness notices shown to the model before the data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    /// Harness lines shown to the model after the data: exit code, duration, full log path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trailer: Option<String>,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_output_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Provenance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<AttachmentReference>>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "js_f64_opt")]
    pub duration_ms: Option<f64>,
    #[serde(
        default,
        deserialize_with = "opt_count",
        skip_serializing_if = "Option::is_none"
    )]
    pub attempts: Option<u64>,
    /// Diagnostic flag only. Successful argument repairs are silent in model context.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repaired: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminate: Option<bool>,
}

impl ToolResult {
    /// A result with nothing but its output.
    pub fn ok(output: String) -> Self {
        Self {
            ok: true,
            output,
            ..Self::default()
        }
    }
}

impl Validate for ToolResult {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        check_attachments(
            self.attachments.as_deref(),
            path,
            "attachments",
            if self.data.as_ref().is_some_and(|d| d["kind"] == "media") {
                crate::attachment::MAX_VIDEO_FILES
            } else {
                crate::attachment::MAX_TOOL_FILES
            },
        )?;
        ensure(
            self.attempts != Some(0),
            path,
            "attempts",
            "Expected a positive number",
        )
    }
}

parsed!(ToolResult);

/// Paths a successful file mutation touched: result data first, the `path` argument second.
pub fn mutated_paths(call: &ToolCall, result: &ToolResult) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(data) = &result.data {
        add_paths(&mut paths, data);
    }
    if let Some(path) = call.args.get("path").filter(|_| paths.is_empty()) {
        add_paths(&mut paths, path);
    }
    paths
}

fn add_paths(paths: &mut Vec<String>, value: &Value) {
    match value {
        Value::String(text) => {
            let path = trim(text);
            if !path.is_empty() && !paths.iter().any(|known| known == path) {
                paths.push(path.to_owned());
            }
        }
        Value::Array(items) => items.iter().for_each(|item| add_paths(paths, item)),
        Value::Object(fields) => {
            if let Some(path) = fields.get("path").filter(|path| path.is_string()) {
                add_paths(paths, path);
            }
            for list in ["files", "edited"]
                .iter()
                .filter_map(|key| fields.get(*key))
            {
                if list.is_array() {
                    add_paths(paths, list);
                }
            }
        }
        _ => {}
    }
}
