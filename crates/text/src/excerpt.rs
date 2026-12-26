//! A bounded excerpt of command output: the head, the windows around errors and the tail.

use std::ops::Range;

use crate::output_fold::is_error_signal_line;
use crate::truncate::{cut_head, truncate_middle};

const ERROR_CONTEXT_LINES: usize = 3;
const MARKER_RESERVE_BYTES: usize = 180;

/// The excerpt and whether anything was left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Excerpt {
    pub text: String,
    pub truncated: bool,
}

/// Cuts `text` to `max_bytes`, keeping both ends where there is room for the marker.
fn clip(text: &str, max_bytes: usize) -> String {
    let middle = truncate_middle(text, max_bytes).text;
    cut_head(&middle, max_bytes).to_owned()
}

/// Joins ranges that overlap or touch; the input is ordered by start.
fn merge_ranges(ranges: impl Iterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

/// Lines and bytes taken from one end, walking `sizes` while both budgets hold.
fn take(sizes: impl Iterator<Item = usize>, lines: usize, bytes: usize) -> (usize, usize) {
    let (mut count, mut used) = (0, 0);
    for size in sizes.take(lines) {
        let cost = size + usize::from(count > 0);
        if used + cost > bytes {
            break;
        }
        used += cost;
        count += 1;
    }
    (count, used)
}

/// Keeps about a quarter from the head, a quarter around error lines and half from the tail.
pub fn smart_excerpt_command_output(text: &str, max_bytes: usize, max_lines: usize) -> Excerpt {
    let lines: Vec<&str> = text.split('\n').collect();
    let excerpt = |text| Excerpt {
        text,
        truncated: true,
    };
    if lines.len() <= max_lines && text.len() <= max_bytes {
        return Excerpt {
            text: text.to_owned(),
            truncated: false,
        };
    }
    if max_bytes == 0 || max_lines == 0 {
        return excerpt(String::new());
    }
    if max_bytes < 100 {
        return excerpt(cut_head(text, max_bytes).to_owned());
    }
    if max_bytes < 240 {
        return excerpt(clip(text, max_bytes));
    }

    let usable = max_bytes.saturating_sub(MARKER_RESERVE_BYTES).max(64);
    let sizes = lines.iter().map(|line| line.len());
    let tail_lines = (max_lines / 2).max(1);
    let (tail_count, tail_bytes) = take(sizes.clone().rev(), tail_lines, usable / 2);
    let tail_start = lines.len() - tail_count;
    let head_lines = (max_lines / 4).max(1);
    let (head_end, head_bytes) = take(sizes.take(tail_start), head_lines, usable / 4);
    if head_end == 0 && tail_count == 0 {
        return excerpt(clip(text, max_bytes));
    }

    let windows = merge_ranges(
        (head_end..tail_start)
            .filter(|&i| is_error_signal_line(lines[i]))
            .map(|i| {
                let start = i.saturating_sub(ERROR_CONTEXT_LINES).max(head_end);
                start..(i + ERROR_CONTEXT_LINES + 1).min(tail_start)
            }),
    );
    let byte_budget = usable.saturating_sub(head_bytes + tail_bytes);
    let line_budget = max_lines.saturating_sub(head_end + tail_count + 6);
    let (mut bytes, mut used) = (0, 0);
    let mut kept: Vec<Range<usize>> = Vec::new();
    for window in windows {
        // Each window also costs the marker before it, and one more marker precedes the tail.
        let markers = kept.len() + 2;
        let mut end = window.start;
        while end < window.end
            && bytes + lines[end].len() < byte_budget
            && used < line_budget
            && head_end + tail_count + used + markers < max_lines
        {
            bytes += lines[end].len() + 1;
            used += 1;
            end += 1;
        }
        if end > window.start {
            kept.push(window.start..end);
        }
    }

    let head = (head_end > 0).then_some(0..head_end);
    let tail = (tail_count > 0).then_some(tail_start..lines.len());
    let merged = merge_ranges(head.into_iter().chain(kept).chain(tail));
    let mut out: Vec<String> = Vec::new();
    let mut shown = 0;
    for range in merged {
        if range.start > shown {
            out.push(format!("[... {} lines omitted ...]", range.start - shown));
        }
        shown = range.end;
        out.extend(lines[range].iter().map(|line| (*line).to_owned()));
    }
    if shown > 0 && shown < lines.len() {
        out.push(format!("[... {} lines omitted ...]", lines.len() - shown));
    }

    let joined = out.join("\n");
    excerpt(if joined.len() > max_bytes {
        clip(&joined, max_bytes)
    } else {
        joined
    })
}
