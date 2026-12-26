//! The answer of a server as the result of a tool.

use fl_base::json::{JsonObject, parse, stringify, stringify_pretty};
use fl_base::redact::redact;
use fl_base::utf16;
use fl_events::ToolResult;
use fl_proto::mcp::{McpAppResult, McpResultData, McpResultKind};
use serde_json::Value;

use crate::schema::same_json;

const MAX_OUTPUT: usize = 2_000_000;
/// A larger result is not kept for the widget: it would weigh down every saved chat.
const MAX_APP_RESULT: usize = 1_000_000;
const MAX_ERROR: usize = 8000;

fn byte_length(base64: &str) -> usize {
    base64
        .chars()
        .filter(|char| !fl_base::strings::is_space(*char))
        .count()
        * 3
        / 4
}

/// One content block as text; binary content is only named.
pub(crate) fn block_text(block: &Value) -> String {
    let Value::Object(fields) = block else {
        return block
            .as_str()
            .map_or_else(|| stringify(block), str::to_owned);
    };
    let text = |key: &str| fields.get(key).and_then(Value::as_str);
    match text("type") {
        Some("text") => text("text").unwrap_or_default().to_owned(),
        Some(kind @ ("image" | "audio")) => {
            let mime = text("mimeType").unwrap_or("unknown");
            format!(
                "[{kind} {mime}, {} bytes]",
                byte_length(text("data").unwrap_or_default())
            )
        }
        Some("resource_link") => {
            format!(
                "[resource {}: {}]",
                text("name").unwrap_or_default(),
                text("uri").unwrap_or_default()
            )
        }
        Some("resource") => {
            let part = |key: &str| {
                fields
                    .get("resource")
                    .and_then(|inner| inner.get(key)?.as_str())
            };
            let uri = part("uri").unwrap_or_default();
            match (part("text"), part("blob")) {
                (Some(text), _) => text.to_owned(),
                (None, Some(blob)) => format!("[resource {uri}, {} bytes]", byte_length(blob)),
                (None, None) => format!("[resource {uri}]"),
            }
        }
        _ => stringify(block),
    }
}

/// The tool behind a result, for the card that shows it.
pub(crate) struct ResultInfo<'a> {
    pub server: &'a str,
    pub server_name: Option<&'a str>,
    pub tool: &'a str,
    pub title: Option<&'a str>,
    /// `ui://` address of the tool's widget.
    pub app: Option<&'a str>,
}

/// Collects parts up to the size limit of an output.
#[derive(Default)]
struct Output {
    text: String,
    units: usize,
    truncated: bool,
}

impl Output {
    fn append(&mut self, part: &str) {
        if part.is_empty() || self.truncated {
            return;
        }
        let separator = if self.text.is_empty() { "" } else { "\n\n" };
        let remaining = MAX_OUTPUT.saturating_sub(self.units + separator.len());
        if remaining == 0 {
            self.truncated = true;
            return;
        }
        let kept = utf16::head(part, remaining);
        self.truncated = kept.len() < part.len();
        self.text.push_str(separator);
        self.text.push_str(kept);
        self.units += separator.len() + utf16::len(kept);
    }
}

/// The structured value is already in the model's text when one block spells it out.
fn repeats_text(content: &[Value], structured: &Value) -> bool {
    content
        .iter()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| parse(block["text"].as_str()?).ok())
        .any(|value| same_json(&value, structured))
}

fn result_data(result: &JsonObject, info: &ResultInfo<'_>) -> McpResultData {
    let app = info.app.map(|uri| {
        let fits = utf16::len(&stringify(&Value::Object(result.clone()))) <= MAX_APP_RESULT;
        McpAppResult {
            uri: uri.to_owned(),
            result: fits.then(|| result.clone()),
        }
    });
    McpResultData {
        kind: McpResultKind::Mcp,
        server: info.server.to_owned(),
        server_name: info.server_name.map(str::to_owned),
        tool: info.tool.to_owned(),
        title: info.title.map(str::to_owned),
        // A widget reads it from `app.result`.
        structured_content: result
            .get("structuredContent")
            .filter(|_| app.is_none())
            .cloned(),
        app,
    }
}

/// A `tools/call` result for the model and the window.
pub(crate) fn mcp_result(result: &JsonObject, info: &ResultInfo<'_>) -> ToolResult {
    let content = result
        .get("content")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut output = Output::default();
    for block in content {
        output.append(&block_text(block));
    }
    let message = output.text.clone();
    let has_text = content.iter().any(|block| {
        block["type"] == "text" && block["text"].as_str().is_some_and(|text| !text.is_empty())
    });
    if let Some(structured) = result.get("structuredContent")
        && (!has_text || (info.app.is_none() && !repeats_text(content, structured)))
    {
        output.append(&format!(
            "Structured result:\n{}",
            stringify_pretty(structured)
        ));
    }
    if output.truncated {
        output.text.push_str("\n\n[MCP output truncated at 2MB]");
    }
    let data = serde_json::to_value(result_data(result, info)).ok();
    if result.get("isError") == Some(&Value::Bool(true)) {
        let error = if message.is_empty() {
            format!(
                "MCP tool {}/{} failed without a message",
                info.server, info.tool
            )
        } else {
            message
        };
        return ToolResult {
            data,
            output: output.text,
            ..failure(&error)
        };
    }
    let text = if output.text.is_empty() {
        "(no output)".to_owned()
    } else {
        output.text
    };
    ToolResult {
        data,
        ..ToolResult::ok(text)
    }
}

/// A failed result with a redacted message.
pub(crate) fn failure(message: &str) -> ToolResult {
    let error = utf16::head(&redact(message), MAX_ERROR).to_owned();
    ToolResult {
        ok: false,
        error: Some(error),
        ..ToolResult::default()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn result(value: Value, app: Option<&str>) -> ToolResult {
        let info = ResultInfo {
            server: "docs",
            server_name: Some("Docs"),
            tool: "read",
            title: Some("Read"),
            app,
        };
        mcp_result(value.as_object().unwrap(), &info)
    }

    #[test]
    fn every_kind_of_content_becomes_text() {
        let result = result(
            json!({"content": [
                {"type": "text", "text": "one"},
                {"type": "image", "mimeType": "image/png", "data": "YW Jj"},
                {"type": "audio"},
                {"type": "resource_link", "name": "n", "uri": "file:///n"},
                {"type": "resource", "resource": {"uri": "file:///t", "text": "body"}},
                {"type": "resource", "resource": {"uri": "file:///b", "blob": "YWJj"}},
                {"type": "resource", "resource": {"uri": "file:///e"}},
                {"type": "other", "a": 1}
            ]}),
            None,
        );
        assert_eq!(
            result.output,
            "one\n\n[image image/png, 3 bytes]\n\n[audio unknown, 0 bytes]\n\n[resource n: file:///n]\n\nbody\n\n[resource file:///b, 3 bytes]\n\n[resource file:///e]\n\n{\"type\":\"other\",\"a\":1}"
        );
        assert!(result.ok);
        assert_eq!(
            result.data,
            Some(
                json!({"kind": "mcp", "server": "docs", "serverName": "Docs", "tool": "read", "title": "Read"})
            )
        );
    }

    #[test]
    fn a_structured_result_is_shown_unless_the_text_already_says_it() {
        let structured = json!({"n": 1});
        let shown = result(
            json!({"content": [{"type": "text", "text": "done"}], "structuredContent": structured}),
            None,
        );
        assert_eq!(shown.output, "done\n\nStructured result:\n{\n  \"n\": 1\n}");
        assert_eq!(shown.data.unwrap()["structuredContent"], structured);
        let repeated = result(
            json!({"content": [{"type": "text", "text": "{\"n\": 1.0}"}], "structuredContent": structured}),
            None,
        );
        assert_eq!(repeated.output, "{\"n\": 1.0}");
        let alone = result(
            json!({"content": [], "structuredContent": structured}),
            None,
        );
        assert!(alone.output.starts_with("Structured result:\n"));
    }

    #[test]
    fn a_widget_gets_the_whole_result_and_the_model_only_the_text() {
        let given =
            json!({"content": [{"type": "text", "text": "done"}], "structuredContent": {"n": 1}});
        let shown = result(given.clone(), Some("ui://a"));
        assert_eq!(shown.output, "done");
        let data = shown.data.unwrap();
        assert_eq!(data["app"], json!({"uri": "ui://a", "result": given}));
        assert_eq!(data.get("structuredContent"), None);
        let large = result(
            json!({"content": [{"type": "text", "text": "a".repeat(MAX_APP_RESULT)}]}),
            Some("ui://a"),
        );
        assert_eq!(large.data.unwrap()["app"], json!({"uri": "ui://a"}));
    }

    #[test]
    fn an_error_of_the_tool_is_a_failure_with_its_words() {
        let failed = result(
            json!({"content": [{"type": "text", "text": "no access"}], "isError": true}),
            None,
        );
        assert!(!failed.ok);
        assert_eq!(
            (failed.output.as_str(), failed.error.as_deref()),
            ("no access", Some("no access"))
        );
        let words = json!([{"type": "text", "text": "The human has control."}]);
        let recovery = json!({"resume": true});
        let held = result(
            json!({"content": words, "structuredContent": recovery, "isError": true}),
            None,
        );
        assert_eq!(held.error.as_deref(), Some("The human has control."));
        assert!(
            held.output.contains("Structured result:"),
            "{}",
            held.output
        );
        assert_eq!(held.data.unwrap()["structuredContent"], recovery);
        let silent = result(json!({"isError": true}), None);
        assert_eq!(
            silent.error.as_deref(),
            Some("MCP tool docs/read failed without a message")
        );
        assert_eq!(result(json!({}), None).output, "(no output)");
    }

    #[test]
    fn a_huge_output_is_cut() {
        let block = json!({"type": "text", "text": "😀".repeat(600_000)});
        let cut = result(json!({"content": [block, block]}), None);
        assert!(cut.output.ends_with("\n\n[MCP output truncated at 2MB]"));
        assert_eq!(utf16::len(&cut.output), MAX_OUTPUT + 31);
    }
}
