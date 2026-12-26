//! A Jupyter notebook as cells of text.

use std::path::Path;

use fl_base::truncate::truncate_head;
use fl_base::utf16;
use fl_events::ToolResult;
use fl_ports::ToolContext;
use fl_tool_util::display_path;
use serde_json::{Map, Value, json};

use super::numbered;
use super::text::{Request, hashline};
use crate::support::succeeded;

const MAX_CELL_OUTPUT_UNITS: usize = 2_000;

fn text_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(lines)) => lines.iter().filter_map(Value::as_str).collect(),
        _ => String::new(),
    }
}

fn clipped(text: &str) -> String {
    if utf16::len(text) > MAX_CELL_OUTPUT_UNITS {
        format!(
            "{}... [truncated]",
            utf16::head(text, MAX_CELL_OUTPUT_UNITS)
        )
    } else {
        text.to_owned()
    }
}

fn output(out: &Map<String, Value>) -> Option<String> {
    let text = |key: &str| out.get(key).and_then(Value::as_str);
    match text("output_type")? {
        "stream" => Some(clipped(text_of(out.get("text")).trim_end())),
        "error" => Some(format!(
            "{}: {}",
            text("ename").unwrap_or("Error"),
            text("evalue").unwrap_or("")
        )),
        "execute_result" | "display_data" => {
            let data = out.get("data")?.as_object()?;
            let plain = text_of(data.get("text/plain"));
            let plain = plain.trim_end();
            let image = data.keys().any(|mime| mime.starts_with("image/"));
            match (plain.is_empty(), image) {
                (false, false) => Some(clipped(plain)),
                (false, true) => Some(format!("{}\n[image output omitted]", clipped(plain))),
                (true, true) => Some("[image output omitted]".into()),
                (true, false) => None,
            }
        }
        _ => None,
    }
}

/// Nothing when the text is not a notebook.
pub(super) fn format(raw: &str) -> Option<String> {
    let notebook: Value = serde_json::from_str(raw).ok()?;
    let mut blocks = Vec::new();
    for (index, cell) in notebook.get("cells")?.as_array()?.iter().enumerate() {
        let Some(cell) = cell.as_object() else {
            continue;
        };
        let text = |key: &str| cell.get(key).and_then(Value::as_str);
        let kind = text("cell_type").unwrap_or("raw");
        let run = match cell.get("execution_count") {
            Some(Value::Number(count)) => format!(" [{count}]"),
            _ => String::new(),
        };
        let id = text("id").map_or_else(String::new, |id| format!(", id: {id}"));
        let mut parts = vec![
            format!("--- Cell {} ({kind}{run}{id}) ---", index + 1),
            text_of(cell.get("source")).trim_end().to_owned(),
        ];
        let outputs: Vec<String> = cell
            .get("outputs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .filter_map(output)
            .filter(|text| !text.is_empty())
            .collect();
        if !outputs.is_empty() {
            parts.push("[Output]".into());
            parts.push(outputs.join("\n"));
        }
        blocks.push(parts.join("\n"));
    }
    Some(blocks.join("\n\n"))
}

/// The requested lines of a formatted notebook.
pub(super) fn result(
    formatted: &str,
    path: &Path,
    context: &ToolContext,
    request: Request,
) -> ToolResult {
    let lines: Vec<&str> = formatted.split('\n').collect();
    let start = request.offset - 1;
    let hashline = hashline(context, path);
    let text: Vec<String> = lines
        .iter()
        .enumerate()
        .skip(start)
        .take(request.limit)
        .map(|(at, line)| numbered::plain(at + 1, line, hashline))
        .collect();
    let cut = truncate_head(&text.join("\n"), request.limit, request.head_budget);
    let end = start + cut.output_lines;
    let mut output = cut.text;
    if end < lines.len() {
        output.push_str(&format!(
            "\n\n[Showing notebook lines {}-{end} of {}. Use offset={} to continue.]",
            start + 1,
            lines.len(),
            end + 1
        ));
    }
    succeeded(
        output,
        json!({
            "kind": "read", "path": display_path(&context.cwd, path), "notebook": true,
            "totalLines": lines.len(), "start": start + 1, "end": end,
        }),
    )
}
