//! A text file as numbered lines: its bounds, its footer and what is remembered of it.

use std::path::{Path, PathBuf};

use fl_base::truncate::truncate_head;
use fl_base::{Abort, Result, task, utf16};
use fl_events::ToolResult;
use fl_ports::{ShownRange, ToolContext};
use fl_tool_util::{
    CodeSymbol, Detected, decode_file_bytes, discover_scoped_instructions_for_file, display_path,
    enclosing_symbol_for_line, extract_code_symbols_for_file,
};
use serde_json::json;

use super::window::{Line, Range, Window, read_window};
use super::{line_slice, numbered};
use crate::support::{failed, split_lines, succeeded};

const MAX_BOUNDARY_SLACK_LINES: usize = 15;
const MAX_ALIGN_UNITS: usize = 512_000;

/// What to read of a text file.
#[derive(Clone, Copy)]
pub(super) struct Request {
    pub offset: usize,
    pub limit: usize,
    pub tail: Option<usize>,
    pub head_budget: usize,
}

pub(super) fn hashline(context: &ToolContext, path: &Path) -> bool {
    context.hashline && !path.to_string_lossy().to_lowercase().ends_with(".py")
}

/// Moves the bounds to those of a symbol that they cut near its start or end.
fn align(symbols: &[CodeSymbol], offset: usize, limit: usize) -> (usize, usize) {
    let mut first = offset;
    let mut last = offset.saturating_add(limit) - 1;
    if let Some(symbol) = enclosing_symbol_for_line(symbols, first)
        && first > symbol.start_line
        && first - symbol.start_line <= MAX_BOUNDARY_SLACK_LINES
    {
        last += first - symbol.start_line;
        first = symbol.start_line;
    }
    if let Some(symbol) = enclosing_symbol_for_line(symbols, last)
        && last < symbol.end_line
        && symbol.end_line - last <= MAX_BOUNDARY_SLACK_LINES
    {
        last = symbol.end_line;
    }
    (first, limit.max((last + 1).saturating_sub(first)))
}

fn remaining_symbols(symbols: &[CodeSymbol], shown_end: usize) -> String {
    let remaining: Vec<&CodeSymbol> = symbols
        .iter()
        .filter(|symbol| symbol.start_line > shown_end)
        .collect();
    if remaining.is_empty() {
        return String::new();
    }
    let listed: Vec<String> = remaining
        .iter()
        .take(12)
        .map(|s| format!("{} (L{}-{})", s.name, s.start_line, s.end_line))
        .collect();
    let more = match remaining.len().checked_sub(12) {
        Some(more) if more > 0 => format!(", +{more} more"),
        _ => String::new(),
    };
    format!(" Remaining symbols in file: {}{more}.", listed.join(", "))
}

/// The wanted lines of a file read whole, with the symbols that shaped the choice.
fn whole(path: &Path, text: &str, request: Request) -> (Window, usize, Vec<CodeSymbol>) {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = split_lines(body);
    if body.is_empty() || body.ends_with('\n') {
        lines.pop();
    }
    let total = lines.len();
    let (mut first, mut limit) = (request.offset, request.limit);
    let mut symbols = Vec::new();
    if let Some(tail) = request.tail {
        first = total.saturating_sub(tail) + 1;
    } else if first <= total && utf16::len(body) <= MAX_ALIGN_UNITS {
        symbols = extract_code_symbols_for_file(&path.to_string_lossy(), &split_lines(body));
        if !symbols.is_empty() {
            (first, limit) = align(&symbols, first, limit);
        }
    }
    let selected = lines
        .iter()
        .skip(first - 1)
        .take(limit)
        .map(|line| Line {
            text: (*line).to_owned(),
            clipped_from: None,
        })
        .collect();
    let window = Window {
        lines: selected,
        first,
        total,
        complete: true,
    };
    (window, limit, symbols)
}

struct Loaded {
    window: Window,
    limit: usize,
    symbols: Vec<CodeSymbol>,
    /// The whole text, for a file small enough to be remembered as read.
    full: Option<String>,
}

fn load(
    path: &Path,
    detected: Detected,
    small: bool,
    request: Request,
    budget: usize,
    signal: &Abort,
) -> Result<Loaded> {
    if small {
        let text = decode_file_bytes(&std::fs::read(path)?).text;
        let (window, limit, symbols) = whole(path, &text, request);
        return Ok(Loaded {
            window,
            limit,
            symbols,
            full: Some(text),
        });
    }
    let range = request
        .tail
        .map_or(Range::From(request.offset), Range::Tail);
    let window = read_window(
        path,
        detected.encoding,
        detected.bom_bytes,
        range,
        request.limit,
        budget,
        signal,
    )?;
    Ok(Loaded {
        window,
        limit: request.limit,
        symbols: Vec::new(),
        full: None,
    })
}

pub(super) async fn read_text(
    path: PathBuf,
    detected: Detected,
    small: bool,
    request: Request,
    notes: Vec<&str>,
    context: ToolContext,
) -> Result<ToolResult> {
    let loaded = task::blocking(
        "read",
        Box::new({
            let (path, signal) = (path.clone(), context.signal.clone());
            let budget = context.limits.max_output_bytes;
            move || load(&path, detected, small, request, budget, &signal)
        }),
    )
    .await;
    if context.signal.is_aborted() {
        return Ok(failed(super::run::ABORTED));
    }
    let Loaded {
        window,
        limit,
        symbols,
        full,
    } = loaded?;
    let relative = display_path(&context.cwd, &path);
    let full_path = path.to_string_lossy();
    let total = window.total;
    let offset = window.first;
    if total == 0 {
        if let Some(full) = &full {
            context.reads.record(&full_path, full);
        }
        return Ok(succeeded(
            "(empty file)".into(),
            json!({ "kind": "read", "path": relative, "totalLines": 0, "start": 0, "end": 0 }),
        ));
    }
    if offset > total {
        return Ok(failed(format!(
            "Offset {offset} is beyond the end of the file ({total} lines)"
        )));
    }

    let hashline = hashline(&context, &path);
    let mut long = false;
    let lines: Vec<String> = window
        .lines
        .iter()
        .enumerate()
        .map(|(at, line)| {
            let (text, cut) =
                numbered::bounded(offset + at, &line.text, line.clipped_from, hashline);
            long |= cut;
            text
        })
        .collect();
    let cut = truncate_head(&lines.join("\n"), limit, request.head_budget);
    if cut.output_lines == 0 {
        return line_slice::read(&path, &context, detected, offset, 0, request.head_budget);
    }
    let end = offset + cut.output_lines - 1;
    let symbols_hint = if end < total {
        remaining_symbols(&symbols, end)
    } else {
        String::new()
    };
    let mut parts = vec![cut.text];
    if long {
        parts.push(
            "[Long lines truncated in place. Use characterOffset on a specific line or narrow with grep.]"
                .into(),
        );
    }
    let next = end + 1;
    if cut.truncated {
        parts.push(format!(
            "[Showing lines {offset}-{end} of {total}. Use offset={next} to continue.{symbols_hint}]"
        ));
    } else if window.complete && end < total {
        parts.push(format!(
            "[{} more lines. Use offset={next} to continue.{symbols_hint}]",
            total - end
        ));
    } else if !window.complete && total >= next {
        parts.push(format!(
            "[File continues after line {end}. Use offset={next} to continue.{symbols_hint}]"
        ));
    }
    if !notes.is_empty() {
        parts.push(notes.join(" "));
    }

    if let Some(full) = &full {
        context.reads.record(&full_path, full);
        let range = ShownRange {
            path: &full_path,
            start: offset,
            end,
        };
        if context.reads.was_range_shown(range, full) {
            return Ok(succeeded(
                format!(
                    "File {relative} lines {offset}-{end} unchanged since earlier read in this session."
                ),
                json!({
                    "kind": "read", "path": relative, "totalLines": total,
                    "start": offset, "end": end, "unchanged": true,
                }),
            ));
        }
        context.reads.mark_range_shown(range, full);
    }

    let scoped = discover_scoped_instructions_for_file(&context.cwd, &path, &|seen| {
        context.reads.mark_instruction_seen(seen)
    });
    let notice = scoped
        .iter()
        .map(|item| {
            format!(
                "<system-reminder>\nScoped instructions from {}:\n\n{}\n</system-reminder>",
                item.path, item.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut result = succeeded(
        parts.join("\n\n"),
        json!({
            "kind": "read", "path": relative,
            "totalLines": window.complete.then_some(total),
            "start": offset, "end": end,
        }),
    );
    result.notice = (!notice.is_empty()).then_some(notice);
    Ok(result)
}
