//! Gives replacement text the line endings of what it replaces.

use std::collections::{HashMap, HashSet};

use fl_text::{DiffLineKind, diff_text};

/// `text` (with `\n` endings) with the endings of `source`; `crlf` is used where the source says
/// nothing. `None` when the source mixes endings and is too large to align.
pub(crate) fn with_endings(source: &str, text: &str, crlf: bool) -> Option<String> {
    let fallback = if crlf { "\r\n" } else { "\n" };
    let mut endings: Vec<&str> = source
        .split('\n')
        .map(|line| if line.ends_with('\r') { "\r\n" } else { "\n" })
        .collect();
    endings.pop();
    if !(endings.contains(&"\n") && endings.contains(&"\r\n")) {
        return Some(if crlf {
            text.replace('\n', "\r\n")
        } else {
            text.to_owned()
        });
    }
    let diff = diff_text(source, text);
    if diff.hunks.is_empty() && (diff.add != 0 || diff.del != 0) {
        return None;
    }
    // New line to the old line it came from.
    let mut origin: HashMap<usize, usize> = HashMap::new();
    let mut added = HashSet::new();
    let (mut removed, mut inserted) = (Vec::new(), Vec::new());
    for line in diff.hunks.iter().flat_map(|hunk| &hunk.lines) {
        let old = line.old_line.map(|number| number as usize - 1);
        let new = line.new_line.map(|number| number as usize - 1);
        match (line.kind, old, new) {
            (DiffLineKind::Ctx, Some(old), Some(new)) => {
                origin.extend(inserted.drain(..).zip(removed.drain(..)));
                removed.clear();
                origin.insert(new, old);
            }
            (DiffLineKind::Del, Some(old), _) => removed.push(old),
            (DiffLineKind::Add, _, Some(new)) => {
                added.insert(new);
                inserted.push(new);
            }
            _ => {}
        }
    }
    origin.extend(inserted.into_iter().zip(removed));
    let mut shift = 0_isize;
    let mut out = String::with_capacity(text.len() + endings.len());
    let mut lines = text.split('\n').enumerate().peekable();
    while let Some((index, line)) = lines.next() {
        let from = origin.get(&index).copied();
        if let Some(from) = from {
            shift = from as isize - index as isize;
        }
        out.push_str(line);
        if lines.peek().is_none() {
            break;
        }
        let kept = if from.is_none() && added.contains(&index) {
            None
        } else {
            usize::try_from(index as isize + shift)
                .ok()
                .and_then(|at| endings.get(at).copied())
        };
        out.push_str(kept.unwrap_or(fallback));
    }
    Some(out)
}
