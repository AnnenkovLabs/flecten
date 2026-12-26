//! The callers of exported signatures that a change altered or removed.

use std::collections::HashSet;
use std::path::Path;

use fl_base::paths::{relative_posix, resolve_from};
use fl_base::{Abort, BoxFuture};
use fl_ports::FileDiagnostics;
use fl_tool_util::{CodeSymbol, extract_code_symbols, extract_js_ts_symbols, is_js_ts_file};

use crate::callers::{CallerHit, MAX_CALLERS, search_callers, server_callers};

const MAX_CHANGED_SYMBOLS: usize = 5;
const REMOVED: &str = "(removed)";

/// An exported definition whose header is not what it was; `line` counts from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedExportedSignature {
    pub name: String,
    pub line: usize,
    pub before_sig: String,
    pub after_sig: String,
}

/// The header of a definition up to its brace, with single spaces.
fn header(lines: &[&str], symbol: &CodeSymbol) -> String {
    let line = lines.get(symbol.start_line - 1).copied().unwrap_or("");
    let head = line.split_once('{').map_or(line, |(head, _)| head);
    head.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Name, line and header of each definition that a caller elsewhere can depend on.
fn signatures(file_path: &str, source: &str) -> Vec<(String, usize, String)> {
    if is_js_ts_file(file_path) {
        return extract_js_ts_symbols(source, file_path)
            .into_iter()
            .filter(|symbol| symbol.exported)
            .map(|symbol| {
                let signature = symbol.signature.unwrap_or_default();
                (symbol.name, symbol.start_line, signature)
            })
            .collect();
    }
    let lines: Vec<&str> = source.split('\n').collect();
    extract_code_symbols(&lines)
        .into_iter()
        .map(|symbol| {
            let signature = header(&lines, &symbol);
            (symbol.name, symbol.start_line, signature)
        })
        .collect()
}

/// Definitions whose header changed; for JavaScript and TypeScript also the removed exports.
pub fn detect_changed_exported_signatures(
    file_path: &str,
    before: &str,
    after: &str,
) -> Vec<ChangedExportedSignature> {
    if before == after {
        return Vec::new();
    }
    let mut old = signatures(file_path, before);
    let mut seen = HashSet::new();
    old.retain(|(name, _, _)| seen.insert(name.clone()));
    let new = signatures(file_path, after);
    let change = |name: &str, line, before_sig: &str, after_sig: &str| ChangedExportedSignature {
        name: name.to_owned(),
        line,
        before_sig: before_sig.to_owned(),
        after_sig: after_sig.to_owned(),
    };
    let mut changes: Vec<_> = new
        .iter()
        .filter_map(|(name, line, signature)| {
            let (_, _, previous) = old.iter().find(|(known, _, _)| known == name)?;
            (previous != signature).then(|| change(name, *line, previous, signature))
        })
        .collect();
    if is_js_ts_file(file_path) {
        let kept: HashSet<&str> = new.iter().map(|(name, _, _)| name.as_str()).collect();
        changes.extend(
            old.iter()
                .filter(|(name, _, _)| !kept.contains(name.as_str()))
                .map(|(name, line, signature)| change(name, *line, signature, REMOVED)),
        );
    }
    changes
}

/// A list of the callers outside the file that were not read yet; `None` when there are none.
pub fn compute_ripple_checklist<'a>(
    cwd: &'a Path,
    file: &'a Path,
    (before, after): (&'a str, &'a str),
    diagnostics: Option<&'a dyn FileDiagnostics>,
    visited: &'a (dyn Fn(&Path) -> bool + Send + Sync),
    signal: &'a Abort,
) -> BoxFuture<'a, Option<String>> {
    Box::pin(async move {
        let changes = detect_changed_exported_signatures(&file.to_string_lossy(), before, after);
        if changes.is_empty() {
            return None;
        }
        let file = resolve_from(cwd, file);
        let selected = &changes[..changes.len().min(MAX_CHANGED_SYMBOLS)];
        let mut callers: Vec<CallerHit> = Vec::new();
        let mut seen = HashSet::new();
        for change in selected {
            if callers.len() >= MAX_CALLERS {
                break;
            }
            let mut found = Vec::new();
            if let Some(diagnostics) = diagnostics
                && change.after_sig != REMOVED
            {
                found = server_callers(&file, after, change, diagnostics, signal).await;
            }
            if found.is_empty() {
                found = search_callers(cwd, &file, &change.name, signal).await;
            }
            for hit in found {
                if visited(&hit.file)
                    || !seen.insert((hit.file.clone(), hit.line, change.name.clone()))
                {
                    continue;
                }
                callers.push(hit);
                if callers.len() >= MAX_CALLERS {
                    break;
                }
            }
        }
        if callers.is_empty() {
            return None;
        }
        let relative = |path: &Path| {
            relative_posix(cwd, path).unwrap_or_else(|| path.to_string_lossy().into_owned())
        };
        let mut lines = vec![
            "## Unvisited Callers Checklist".to_owned(),
            String::new(),
            format!("Changed exported signatures in `{}`:", relative(&file)),
        ];
        lines.extend(selected.iter().map(|change| {
            format!(
                "- `{}`: `{}` -> `{}`",
                change.name, change.before_sig, change.after_sig
            )
        }));
        lines.push(String::new());
        lines.push("External callers to verify:".to_owned());
        lines.extend(callers.iter().map(|hit| {
            let detail = if hit.snippet.is_empty() {
                String::new()
            } else {
                format!(": `{}`", hit.snippet)
            };
            format!(
                "- [ ] `{}:{}` (`{}`){detail}",
                relative(&hit.file),
                hit.line,
                hit.symbol
            )
        }));
        Some(lines.join("\n"))
    })
}
