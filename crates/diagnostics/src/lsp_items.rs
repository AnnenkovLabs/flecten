//! The diagnostics a language server publishes, as messages about a file.

use std::path::Path;

use fl_ports::{DiagnosticItem, DiagnosticSeverity};
use serde_json::Value;

/// Errors and warnings of the published list; hints and notes are left out.
pub(crate) fn published_items(file: &Path, raw: &Value, server: &str) -> Vec<DiagnosticItem> {
    let entries = raw.as_array().map(Vec::as_slice).unwrap_or_default();
    let position =
        |entry: &Value, key: &str| entry["range"]["start"][key].as_u64().unwrap_or(0) as u32 + 1;
    entries
        .iter()
        .filter_map(|entry| {
            let severity = match entry["severity"].as_u64() {
                Some(1) => DiagnosticSeverity::Error,
                Some(2) => DiagnosticSeverity::Warning,
                _ => return None,
            };
            let code = match &entry["code"] {
                Value::Null => None,
                Value::String(code) => Some(code.clone()),
                other => Some(other.to_string()),
            };
            Some(DiagnosticItem {
                file: file.to_string_lossy().into_owned(),
                line: position(entry, "line"),
                column: position(entry, "character"),
                severity: Some(severity),
                code,
                source: Some(entry["source"].as_str().unwrap_or(server).to_owned()),
                message: entry["message"].as_str()?.to_owned(),
            })
        })
        .collect()
}
