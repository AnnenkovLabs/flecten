//! A folder as a numbered list.

use std::path::Path;

use fl_base::fs::{EntryKind, read_dir_sorted};
use fl_base::{Result, strings::locale_compare};
use fl_events::ToolResult;
use fl_ports::ToolContext;
use fl_tool_util::display_path;
use serde_json::json;

use crate::glob::Ignores;
use crate::support::succeeded;

const SKIPPED: &[&str] = &[".git", ".flecten-migration", ".flecten-scratch"];

pub(super) fn read(
    path: &Path,
    context: &ToolContext,
    offset: usize,
    limit: usize,
) -> Result<ToolResult> {
    let relative = display_path(&context.cwd, path);
    let mut ignores = Ignores::new(&context.cwd);
    let mut entries = Vec::new();
    for entry in read_dir_sorted(path)? {
        if SKIPPED.contains(&entry.name.as_str()) {
            continue;
        }
        let below = if relative == "." {
            entry.name.clone()
        } else {
            format!("{relative}/{}", entry.name)
        };
        let folder = entry.kind == EntryKind::Dir;
        if ignores.ignored(&below, folder) {
            continue;
        }
        let mark = if folder { "/" } else { "" };
        entries.push(format!("{}{mark}", entry.name));
    }
    entries.sort_by(|a, b| {
        b.ends_with('/')
            .cmp(&a.ends_with('/'))
            .then_with(|| locale_compare(a, b))
    });
    let total = entries.len();
    let start = offset - 1;
    let shown: Vec<String> = entries
        .iter()
        .enumerate()
        .skip(start)
        .take(limit)
        .map(|(at, name)| format!("{}: {name}", at + 1))
        .collect();
    let end = start + shown.len();
    let body = if shown.is_empty() {
        "(empty directory)".into()
    } else {
        shown.join("\n")
    };
    let mut output = format!("Directory {relative} ({total} entries):\n{body}");
    if end < total {
        output.push_str(&format!(
            "\n\n[Showing {} of {total} entries. Use offset={} to continue.]",
            shown.len(),
            end + 1
        ));
    }
    Ok(succeeded(
        output,
        json!({
            "kind": "read", "path": relative, "directory": true,
            "totalLines": total, "start": start + 1, "end": end,
        }),
    ))
}
