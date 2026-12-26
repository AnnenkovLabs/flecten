//! Positions for a language server, and what it answers as text. Columns count UTF-16 units.

use std::path::Path;

use fl_base::utf16;
use fl_tool_util::display_path;
use serde::Serialize;
use serde_json::Value;

const MAX_LOCATIONS: usize = 50;
const MAX_SYMBOLS: usize = 80;

#[derive(Serialize)]
pub(crate) struct Location {
    pub path: String,
    pub line: u64,
    pub column: u64,
}

#[derive(Serialize)]
pub(crate) struct Symbol {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub line: u64,
    pub column: u64,
    pub depth: usize,
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// `name#2` asks for the second occurrence.
fn parse_symbol(raw: &str) -> (&str, usize, bool) {
    if let Some((name, suffix)) = raw.rsplit_once('#')
        && !name.is_empty()
        && !suffix.is_empty()
        && suffix.bytes().all(|byte| byte.is_ascii_digit())
        && let Ok(occurrence) = suffix.parse::<usize>()
        && occurrence > 0
    {
        return (name, occurrence, true);
    }
    (raw, 1, false)
}

/// The columns of `symbol` in `line`, as a whole word if it is one anywhere.
fn occurrences(line: &str, symbol: &str) -> Vec<u64> {
    let mut all = Vec::new();
    let mut words = Vec::new();
    let mut from = 0;
    while let Some(found) = line[from..].find(symbol) {
        let at = from + found;
        let column = utf16::units_before(line, at) as u64 + 1;
        all.push(column);
        let before = line[..at].chars().next_back().is_some_and(is_ident);
        let after = line[at + symbol.len()..]
            .chars()
            .next()
            .is_some_and(is_ident);
        let start = !symbol.starts_with(is_ident) || !before;
        let end = !symbol.ends_with(is_ident) || !after;
        if start && end {
            words.push(column);
        }
        from = at + line[at..].chars().next().map_or(1, char::len_utf8);
        if symbol.is_empty() {
            break;
        }
    }
    if words.is_empty() { all } else { words }
}

fn first_identifier(line: &str) -> u64 {
    line.find(is_ident)
        .map_or(1, |at| utf16::units_before(line, at) as u64 + 1)
}

/// The line and column a position operation asks about.
pub(crate) fn resolve_position(
    content: &str,
    line: Option<u64>,
    column: Option<u64>,
    symbol: Option<&str>,
) -> Result<(u64, u64), String> {
    let lines: Vec<&str> = content
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let target = |line: u64| {
        usize::try_from(line)
            .ok()
            .and_then(|line| lines.get(line.checked_sub(1)?).copied())
            .ok_or_else(|| format!("Line {line} is out of range ({} lines).", lines.len()))
    };
    let Some(symbol) = symbol.filter(|symbol| !symbol.is_empty()) else {
        let line = line.ok_or("Provide line (or symbol) for this LSP operation.")?;
        let text = target(line)?;
        return Ok((line, column.unwrap_or_else(|| first_identifier(text))));
    };
    let (name, occurrence, explicit) = parse_symbol(symbol);
    if let Some(line) = line {
        return occurrences(target(line)?, name)
            .get(occurrence - 1)
            .map(|column| (line, *column))
            .ok_or_else(|| {
                format!("Symbol \"{name}\" (occurrence #{occurrence}) not found on line {line}.")
            });
    }
    let matches: Vec<(u64, u64)> = lines
        .iter()
        .enumerate()
        .flat_map(|(index, line)| {
            occurrences(line, name)
                .into_iter()
                .map(move |column| (index as u64 + 1, column))
        })
        .collect();
    match matches.as_slice() {
        [] => Err(format!("Symbol \"{name}\" not found in file.")),
        _ if explicit => matches.get(occurrence - 1).copied().ok_or_else(|| {
            format!(
                "Symbol \"{name}\" (occurrence #{occurrence}) out of range ({} matches).",
                matches.len()
            )
        }),
        [only] => Ok(*only),
        _ => {
            let sample: Vec<String> = matches
                .iter()
                .take(6)
                .map(|(line, column)| format!("L{line}:{column}"))
                .collect();
            let more = if matches.len() > 6 { ", ..." } else { "" };
            Err(format!(
                "Symbol \"{name}\" appears {} times ({}{more}). Pass line to disambiguate.",
                matches.len(),
                sample.join(", ")
            ))
        }
    }
}

fn uri_path(cwd: &Path, uri: &str) -> String {
    url::Url::parse(uri)
        .ok()
        .filter(|url| url.scheme() == "file")
        .and_then(|url| url.to_file_path().ok())
        .map_or_else(|| uri.to_owned(), |path| display_path(cwd, &path))
}

/// Where the first range that is there starts.
fn position(item: &Value, ranges: &[&str]) -> (u64, u64) {
    let start = ranges
        .iter()
        .find_map(|key| item.get(*key).filter(|range| !range.is_null()))
        .and_then(|range| range.get("start"));
    let part = |key| {
        start
            .and_then(|start| start.get(key))
            .and_then(Value::as_u64)
            .map_or(1, |value| value + 1)
    };
    (part("line"), part("character"))
}

pub(crate) fn locations(cwd: &Path, raw: &Value) -> Vec<Location> {
    let items = match raw {
        Value::Array(items) => items.as_slice(),
        Value::Object(_) => std::slice::from_ref(raw),
        _ => &[],
    };
    items
        .iter()
        .take(MAX_LOCATIONS)
        .filter_map(|item| {
            let uri = item
                .get("uri")
                .and_then(Value::as_str)
                .or_else(|| item.get("targetUri").and_then(Value::as_str))?;
            let ranges = ["range", "targetSelectionRange", "targetRange"];
            let (line, column) = position(item, &ranges);
            Some(Location {
                path: uri_path(cwd, uri),
                line,
                column,
            })
        })
        .collect()
}

pub(crate) fn format_locations(locations: &[Location], total: usize) -> String {
    if locations.is_empty() {
        return "No locations found.".into();
    }
    let mut lines: Vec<String> = locations
        .iter()
        .map(|at| format!("- {}:{}:{}", at.path, at.line, at.column))
        .collect();
    if total > MAX_LOCATIONS {
        lines.push(format!("... and {} more", total - MAX_LOCATIONS));
    }
    lines.join("\n")
}

pub(crate) fn format_hover(raw: &Value) -> String {
    let trimmed = |value: &Value| {
        value
            .as_str()
            .or_else(|| value.get("value").and_then(Value::as_str))
            .map(|text| fl_base::strings::trim(text).to_owned())
            .filter(|text| !text.is_empty())
    };
    let found = match raw.get("contents") {
        Some(Value::Array(parts)) => {
            let parts: Vec<String> = parts.iter().filter_map(trimmed).collect();
            Some(parts.join("\n\n")).filter(|text| !text.is_empty())
        }
        Some(contents) => trimmed(contents),
        None => None,
    };
    found.unwrap_or_else(|| "No hover information available.".into())
}

fn walk(cwd: &Path, entries: &[Value], depth: usize, out: &mut Vec<Symbol>) {
    for item in entries {
        if out.len() >= MAX_SYMBOLS {
            return;
        }
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let location = item
            .get("location")
            .and_then(|location| Some((location.get("uri")?.as_str()?, location)));
        let (path, detail, (line, column)) = match location {
            Some((uri, location)) => (
                Some(uri_path(cwd, uri)),
                None,
                position(location, &["range"]),
            ),
            None => {
                let detail = item
                    .get("detail")
                    .and_then(Value::as_str)
                    .filter(|detail| !detail.is_empty())
                    .map(str::to_owned);
                (None, detail, position(item, &["selectionRange", "range"]))
            }
        };
        out.push(Symbol {
            name: name.to_owned(),
            detail,
            path,
            line,
            column,
            depth,
        });
        if let Some(children) = item.get("children").and_then(Value::as_array) {
            walk(cwd, children, depth + 1, out);
        }
    }
}

pub(crate) fn symbols(cwd: &Path, raw: &Value) -> Vec<Symbol> {
    let mut out = Vec::new();
    if let Some(entries) = raw.as_array() {
        walk(cwd, entries, 0, &mut out);
    }
    out
}

pub(crate) fn format_symbols(symbols: &[Symbol]) -> String {
    if symbols.is_empty() {
        return "No symbols found.".into();
    }
    symbols
        .iter()
        .map(|symbol| {
            let indent = "  ".repeat(symbol.depth);
            let Symbol {
                name, line, column, ..
            } = symbol;
            match (&symbol.path, &symbol.detail) {
                (Some(path), _) => format!("{indent}- {name} ({path}:{line}:{column})"),
                (None, detail) => {
                    let detail = detail
                        .as_ref()
                        .map_or_else(String::new, |detail| format!(" : {detail}"));
                    format!("{indent}- {name}{detail} (line {line}:{column})")
                }
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_resolve_to_utf16_columns() {
        let text = "let a = foo(foobar);\r\n// \u{1f600} foo";
        assert_eq!(
            resolve_position(text, Some(1), None, Some("foo")),
            Ok((1, 9))
        );
        assert_eq!(
            resolve_position(text, None, None, Some("foo#2")),
            Ok((2, 7))
        );
        assert!(
            resolve_position(text, None, None, Some("foo")).is_err_and(|e| e.contains("2 times"))
        );
        assert_eq!(resolve_position(text, Some(1), None, None), Ok((1, 1)));
        assert!(resolve_position(text, Some(9), None, None).is_err());

        let code = "export function alpha(x: number) {\n  return alpha(x) + beta(x);\n}\nconst beta = (n: number) => n * 2;";
        let at = |line, symbol| resolve_position(code, line, None, symbol);
        assert_eq!(at(Some(2), Some("alpha")), Ok((2, 10)));
        assert_eq!(at(None, Some("beta#2")), Ok((4, 7)));
        assert_eq!(at(Some(1), None), Ok((1, 1)));
        assert!(at(None, Some("alpha")).is_err_and(|error| error.contains("appears 2 times")));
    }

    #[test]
    fn a_null_range_leaves_the_place_to_the_next_one() {
        let raw = serde_json::json!({
            "targetUri": "untitled:1",
            "targetSelectionRange": null,
            "targetRange": { "start": { "line": 5, "character": 2 } },
        });
        let found = locations(Path::new("/"), &raw);
        assert_eq!((found[0].line, found[0].column), (6, 3));
    }
}
