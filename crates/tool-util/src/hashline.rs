//! Lines named by number and a short hash of their text, and edits that use those names.

use fl_base::strings::trim;
use serde::Deserialize;

/// A `LINE:HH` reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashRef {
    pub line: usize,
    pub hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HashOp {
    Replace,
    Delete,
    InsertAfter,
}

/// One hashline operation; `start` and `end` are `LINE:HH` references from hashline read output.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HashEditOp {
    pub op: HashOp,
    pub start: String,
    #[serde(default)]
    pub end: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
}

/// The file after all edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashApplied {
    pub body: String,
    pub applied: usize,
}

struct Line<'a> {
    text: &'a str,
    ending: &'static str,
}

struct Planned<'a> {
    index: usize,
    start: usize,
    end: usize,
    insert: bool,
    lines: Vec<&'a str>,
}

/// Deterministic 2-char lowercase hex hash of one line (FNV-1a folded to 8 bits).
pub fn hash_line(line: &str) -> String {
    let hash = line.encode_utf16().fold(0x811c_9dc5_u32, |hash, unit| {
        (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193)
    });
    let half = (hash >> 16) ^ (hash & 0xffff);
    format!("{:02x}", ((half >> 8) ^ half) & 0xff)
}

/// `42:a3|content`.
pub fn format_hashline(line_number: usize, content: &str) -> String {
    format!("{line_number}:{}|{content}", hash_line(content))
}

/// The digits, the separator, the two hex characters and what follows.
fn split_reference(text: &str) -> Option<(&str, u8, &str, &str)> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let separator = *text.as_bytes().get(digits)?;
    let hash = text.get(digits + 1..digits + 3)?;
    let valid = digits > 0
        && matches!(separator, b':' | b'#')
        && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
    valid.then(|| (&text[..digits], separator, hash, &text[digits + 3..]))
}

/// Line number and hash of `42:a3` or `42#a3`; a copied `42:a3|text` prefix is accepted too.
pub fn parse_hash_ref(reference: &str) -> Option<HashRef> {
    let (digits, _, hash, rest) = split_reference(trim(reference))?;
    if !(rest.is_empty() || rest.starts_with(['|', ':'])) {
        return None;
    }
    let line: u64 = digits.parse().ok()?;
    (1..1 << 53).contains(&line).then(|| HashRef {
        line: line as usize,
        hash: hash.to_ascii_lowercase(),
    })
}

/// Drops a copied `42:a3|` or `42#a3:` prefix so pasted hashline output still matches the file.
pub fn strip_hashline_prefix(line: &str) -> &str {
    match split_reference(line) {
        Some((_, b':', _, rest)) => rest.strip_prefix('|').unwrap_or(line),
        Some((_, _, _, rest)) => rest.strip_prefix(':').unwrap_or(line),
        None => line,
    }
}

fn split_lines(body: &str) -> Vec<Line<'_>> {
    body.split_inclusive('\n')
        .map(|line| {
            let (text, ending) = match line.strip_suffix("\r\n") {
                Some(text) => (text, "\r\n"),
                None => match line.strip_suffix('\n') {
                    Some(text) => (text, "\n"),
                    None => (line, ""),
                },
            };
            Line { text, ending }
        })
        .collect()
}

/// The lines of new content, without their endings.
fn content_lines(content: &str) -> Vec<&str> {
    split_lines(content).iter().map(|line| line.text).collect()
}

fn conflicts(left: &Planned<'_>, right: &Planned<'_>) -> bool {
    match (left.insert, right.insert) {
        (true, true) => left.start == right.start,
        (false, false) => left.start <= right.end && right.start <= left.end,
        (true, false) => right.start <= left.start && left.start < right.end,
        (false, true) => left.start <= right.start && right.start < left.end,
    }
}

/// Applies hashline edits atomically: every reference is checked against the current file first,
/// and one stale hash rejects the whole batch with the current `LINE:HH|text` of that line.
/// Edits apply bottom-up and keep each line's own ending, so CRLF and mixed files stay intact.
pub fn apply_hash_edits(body: &str, edits: &[HashEditOp]) -> Result<HashApplied, String> {
    if edits.is_empty() {
        return Err("hashEdits must contain at least one edit".into());
    }
    let mut lines = split_lines(body);
    let fallback = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let mut errors = Vec::new();
    let mut planned = Vec::new();
    let check = |errors: &mut Vec<String>, index: usize, label: &str, raw: &str| {
        let number = index + 1;
        let Some(reference) = parse_hash_ref(raw) else {
            errors.push(format!(
                "Edit {number}: {label} \"{raw}\" is not a LINE:HH reference"
            ));
            return None;
        };
        let Some(line) = lines.get(reference.line - 1) else {
            errors.push(format!(
                "Edit {number}: {label} line {} is past the end ({} lines)",
                reference.line,
                lines.len()
            ));
            return None;
        };
        if hash_line(line.text) != reference.hash {
            errors.push(format!(
                "Edit {number}: {label} {}:{} is stale; the line is now {}",
                reference.line,
                reference.hash,
                format_hashline(reference.line, line.text)
            ));
            return None;
        }
        Some(reference.line)
    };
    for (index, edit) in edits.iter().enumerate() {
        let start = check(&mut errors, index, "start", &edit.start);
        let content = content_lines(edit.content.as_deref().unwrap_or(""));
        if edit.op == HashOp::InsertAfter {
            if edit.end.is_some() {
                errors.push(format!("Edit {}: insert_after takes no end", index + 1));
            } else if let Some(start) = start {
                planned.push(Planned {
                    index,
                    start,
                    end: start,
                    insert: true,
                    lines: content,
                });
            }
            continue;
        }
        let end = match &edit.end {
            Some(end) => check(&mut errors, index, "end", end),
            None => start,
        };
        let (Some(start), Some(end)) = (start, end) else {
            continue;
        };
        if end < start {
            errors.push(format!(
                "Edit {}: end line {end} is before start line {start}",
                index + 1
            ));
            continue;
        }
        planned.push(Planned {
            index,
            start,
            end,
            insert: false,
            lines: if edit.op == HashOp::Delete {
                Vec::new()
            } else {
                content
            },
        });
    }
    for (left, a) in planned.iter().enumerate() {
        for b in &planned[left + 1..] {
            if conflicts(a, b) {
                errors.push(format!(
                    "Edit {} overlaps edit {}; merge them into one edit",
                    b.index + 1,
                    a.index + 1
                ));
            }
        }
    }
    if !errors.is_empty() {
        return Err(format!("No changes applied.\n{}", errors.join("\n")));
    }

    let applied = planned.len();
    // An insert after a line goes below a change of that line.
    planned.sort_by_key(|item| std::cmp::Reverse((item.start, item.insert)));
    for item in planned {
        let added = |ending| item.lines.iter().map(move |&text| Line { text, ending });
        if item.insert {
            if item.lines.is_empty() {
                continue;
            }
            let mut new: Vec<Line<'_>> = added(fallback).collect();
            let target = &mut lines[item.start - 1];
            if target.ending.is_empty() {
                target.ending = fallback;
                if let Some(last) = new.last_mut() {
                    last.ending = "";
                }
            }
            lines.splice(item.start..item.start, new);
            continue;
        }
        let first = lines[item.start - 1].ending;
        let tail = lines[item.end - 1].ending;
        let ending = if first.is_empty() { fallback } else { first };
        let mut new: Vec<Line<'_>> = added(ending).collect();
        if let Some(last) = new.last_mut() {
            last.ending = tail;
        }
        lines.splice(item.start - 1..item.end, new);
    }
    Ok(HashApplied {
        body: lines
            .iter()
            .flat_map(|line| [line.text, line.ending])
            .collect(),
        applied,
    })
}
