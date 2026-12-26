//! Lines with their numbers, or their numbers and hashes.

use fl_base::utf16;
use fl_tool_util::{format_hashline, hash_line};

const MAX_DISPLAY_UNITS: usize = 2_000;

pub(super) fn plain(number: usize, line: &str, hashline: bool) -> String {
    if hashline {
        format_hashline(number, line)
    } else {
        format!("{number}: {line}")
    }
}

/// The line, or its start and how to see the rest; true in the second case.
pub(super) fn bounded(
    number: usize,
    line: &str,
    clipped_from: Option<usize>,
    hashline: bool,
) -> (String, bool) {
    let units = utf16::len(line);
    if units <= MAX_DISPLAY_UNITS && clipped_from.is_none() {
        return (plain(number, line, hashline), false);
    }
    let full = clipped_from.map_or(units, |full| full.max(units));
    let preview = utf16::head(line, MAX_DISPLAY_UNITS);
    let shown = format!(
        "{preview}... [line truncated, {full} chars; use offset={number} and characterOffset={} to inspect]",
        utf16::len(preview)
    );
    let text = if hashline && clipped_from.is_none() {
        format!("{number}:{}|{shown}", hash_line(line))
    } else {
        format!("{number}: {shown}")
    };
    (text, true)
}
