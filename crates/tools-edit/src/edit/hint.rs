//! What to tell a model whose `oldString` is nowhere in the file.

use std::collections::HashMap;

use fl_base::strings::trim;
use fl_base::utf16;
use fl_tool_util::strip_hashline_prefix;

use super::matching::exact_matches;

/// A line without the `N: ` or `LINE:HH|` that read output puts before it.
fn without_number(line: &str) -> Option<&str> {
    let unhashed = strip_hashline_prefix(line);
    if unhashed != line {
        return Some(unhashed);
    }
    let digits = line.trim_start_matches(' ');
    let rest = digits.trim_start_matches(|char: char| char.is_ascii_digit());
    if rest.len() == digits.len() {
        return None;
    }
    let rest = rest.strip_prefix(':')?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

pub(super) fn has_line_numbers(body: &str, old: &str) -> bool {
    let stripped: Option<Vec<_>> = old.split('\n').map(without_number).collect();
    stripped.is_some_and(|lines| !exact_matches(body, &lines.join("\n")).is_empty())
}

/// The likely cause, or the closest place in the file; empty when there is nothing to say.
pub fn mismatch_hint(body: &str, old: &str, new: Option<&str>) -> String {
    if has_line_numbers(body, old) {
        return " Hint: remove the \"N: \" line-number prefixes copied from read output.".into();
    }
    if let Some(new) = new
        && utf16::len(trim(new)) >= 20
        && !exact_matches(body, new).is_empty()
    {
        return " Hint: newString is already present in the file; this edit may already be applied."
            .into();
    }
    closest(body, old).unwrap_or_default()
}

/// The place where the most lines of `old` stand at their distances from each other.
fn closest(body: &str, old: &str) -> Option<String> {
    let wanted: Vec<_> = old.split('\n').collect();
    let mut offsets: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut keyed = 0;
    for (offset, line) in wanted.iter().enumerate() {
        let line = trim(line);
        if utf16::len(line) >= 4 {
            offsets.entry(line).or_default().push(offset);
            keyed += 1;
        }
    }
    if keyed == 0 {
        return None;
    }
    let normalized = body.replace("\r\n", "\n");
    let lines: Vec<_> = normalized.split('\n').collect();
    // Start line to its votes and the order it first got one, which settles a tie.
    let mut votes: HashMap<usize, (usize, usize)> = HashMap::new();
    for (index, line) in lines.iter().enumerate() {
        for offset in offsets.get(trim(line)).into_iter().flatten() {
            let order = votes.len();
            let start = index.saturating_sub(*offset);
            votes.entry(start).or_insert((0, order)).0 += 1;
        }
    }
    let (&start, &(count, _)) = votes
        .iter()
        .max_by_key(|(_, (count, order))| (*count, usize::MAX - order))?;
    if count * 2 < keyed {
        return None;
    }
    let from = start.saturating_sub(2);
    let to = lines.len().min(start + 12.min((wanted.len() + 2).max(8)));
    let shown: Vec<_> = (from..to)
        .map(|at| {
            let line = lines[at];
            let clipped = utf16::head(line, 200);
            let more = if clipped.len() < line.len() {
                "..."
            } else {
                ""
            };
            format!("{}: {clipped}{more}", at + 1)
        })
        .collect();
    Some(format!(
        " Hint: closest match is around line {}; check exact indentation and surrounding lines:\n\n{}",
        start + 1,
        shown.join("\n")
    ))
}
