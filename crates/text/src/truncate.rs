//! Clipping long text by bytes or lines while saying what was left out.

/// A clipped text and what it lost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Truncation {
    pub text: String,
    pub truncated: bool,
    /// Characters (UTF-16 units) for a byte clip, lines for a line clip.
    pub removed: usize,
    pub total_lines: usize,
    pub output_lines: usize,
}

impl Truncation {
    fn whole(text: &str, lines: usize) -> Self {
        Self {
            text: text.to_owned(),
            truncated: false,
            removed: 0,
            total_lines: lines,
            output_lines: lines,
        }
    }
}

/// `512B`, `1.5KB` or `2.0MB`.
pub fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    if bytes < KB {
        format!("{bytes}B")
    } else if bytes < KB * KB {
        format!("{:.1}KB", bytes as f64 / KB as f64)
    } else {
        format!("{:.1}MB", bytes as f64 / (KB * KB) as f64)
    }
}

/// Lines in `text`; zero for empty text.
pub fn line_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    1 + text.bytes().filter(|b| *b == b'\n').count()
}

/// The longest prefix of whole characters within `max_bytes`.
pub fn cut_head(text: &str, max_bytes: usize) -> &str {
    &text[..text.floor_char_boundary(max_bytes)]
}

fn cut_tail(text: &str, max_bytes: usize) -> &str {
    &text[text.ceil_char_boundary(text.len().saturating_sub(max_bytes))..]
}

/// Keeps the start and the end within about `max_bytes`, with a marker in between.
pub fn truncate_middle(text: &str, max_bytes: usize) -> Truncation {
    let total_lines = line_count(text);
    if text.len() <= max_bytes {
        return Truncation::whole(text, total_lines);
    }
    let budget = max_bytes.saturating_sub(80);
    let head = cut_head(text, budget / 2);
    let tail = cut_tail(text, budget - budget / 2);
    let units = |s: &str| s.encode_utf16().count();
    let removed = units(text).saturating_sub(units(head) + units(tail));
    Truncation {
        text: format!("{head}\n\n[... {removed} chars omitted ...]\n\n{tail}"),
        truncated: true,
        removed,
        total_lines,
        output_lines: line_count(head) + line_count(tail),
    }
}

/// Keeps the first and last halves of `max_lines`.
pub fn truncate_lines(text: &str, max_lines: usize) -> Truncation {
    let lines: Vec<&str> = text.split('\n').collect();
    let total = lines.len();
    let half = (max_lines / 2).max(1);
    if total <= max_lines || total <= half * 2 {
        return Truncation::whole(text, total);
    }
    let removed = total - half * 2;
    let head = lines[..half].join("\n");
    let tail = lines[total - half..].join("\n");
    Truncation {
        text: format!("{head}\n\n[... {removed} lines omitted ...]\n\n{tail}"),
        truncated: true,
        removed,
        total_lines: total,
        output_lines: half * 2,
    }
}

/// Keeps whole leading lines within both limits.
pub fn truncate_head(text: &str, max_lines: usize, max_bytes: usize) -> Truncation {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut kept = 0;
    let mut bytes = 0;
    while kept < lines.len().min(max_lines) && bytes + lines[kept].len() < max_bytes {
        bytes += lines[kept].len() + 1;
        kept += 1;
    }
    Truncation {
        text: lines[..kept].join("\n"),
        truncated: kept < lines.len(),
        removed: lines.len() - kept,
        total_lines: lines.len(),
        output_lines: kept,
    }
}
