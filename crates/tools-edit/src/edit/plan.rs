//! The new text of a file under all replacements of one call, or why there is none.

use fl_tool_util::apply_hash_edits;

use super::endings::with_endings;
use super::hint::mismatch_hint;
use super::matching::{Match, MatchStrategy, find_edit_matches};
use super::{EditArgs, Replacement};

pub(super) struct Planned {
    pub body: String,
    pub count: usize,
    /// ` (how it matched)` or empty, then the unit of `count`.
    pub label: String,
    pub unit: &'static str,
    /// Whether a place was found by something weaker than its whole text.
    pub guessed: bool,
}

struct Selected {
    at: Match,
    text: String,
    hunk: usize,
}

fn note(strategy: MatchStrategy) -> Option<&'static str> {
    Some(match strategy {
        MatchStrategy::Exact => return None,
        MatchStrategy::Indent => "indentation aligned",
        MatchStrategy::TrimEnd => "trailing whitespace normalized",
        MatchStrategy::Unicode => "punctuation normalized",
        MatchStrategy::Whitespace => "whitespace normalized",
        MatchStrategy::Escape => "escapes normalized",
        MatchStrategy::TrimmedBoundary => "blank boundary lines ignored",
        MatchStrategy::BlockAnchor => "matched by first and last line",
        MatchStrategy::ContextAware => "matched by surrounding lines",
    })
}

fn line_number(body: &str, offset: usize) -> usize {
    1 + body.as_bytes()[..offset]
        .iter()
        .filter(|&&byte| byte == b'\n')
        .count()
}

/// The `LINE:HH` edits or the text replacements of the call, applied to `body`.
pub(super) fn plan(args: &EditArgs, body: &str) -> Result<Planned, String> {
    if let Some(edits) = &args.hash_edits {
        let applied = apply_hash_edits(body, edits)?;
        return Ok(Planned {
            body: applied.body,
            count: applied.applied,
            label: " (hashline)".into(),
            unit: "hashline edit(s)",
            // Two hex digits name a line only to someone who read this version of the file.
            guessed: true,
        });
    }
    replace(&hunks(args)?, body)
}

fn hunks(args: &EditArgs) -> Result<Vec<(&str, &str, bool)>, String> {
    let hunk = |replacement: &'_ Replacement| replacement.replace_all == Some(true);
    if let Some(edits) = &args.edits {
        if args.old_string.is_some() || args.new_string.is_some() {
            return Err("Pass either oldString/newString or edits, not both".into());
        }
        if edits.is_empty() {
            return Err("edits must contain at least one hunk".into());
        }
        return Ok(edits
            .iter()
            .map(|edit| {
                (
                    edit.old_string.as_str(),
                    edit.new_string.as_str(),
                    hunk(edit),
                )
            })
            .collect());
    }
    match (&args.old_string, &args.new_string) {
        (Some(old), Some(new)) => Ok(vec![(old, new, args.replace_all == Some(true))]),
        _ => Err("oldString and newString are required when edits is not provided".into()),
    }
}

fn replace(hunks: &[(&str, &str, bool)], body: &str) -> Result<Planned, String> {
    let mut selected = Vec::new();
    let mut loosest: Option<MatchStrategy> = None;
    let mut anchored = Vec::new();
    for (index, &(old, new, replace_all)) in hunks.iter().enumerate() {
        let label = if hunks.len() > 1 {
            format!("Hunk {}: ", index + 1)
        } else {
            String::new()
        };
        let old = old.replace("\r\n", "\n");
        let new = new.replace("\r\n", "\n");
        if old == new {
            return Err(format!("{label}oldString and newString are identical"));
        }
        if old.is_empty() {
            return Err(format!(
                "{label}oldString must not be empty; use write for a new file"
            ));
        }
        let found = find_edit_matches(body, &old, &new, replace_all);
        if found.matches.is_empty() {
            return Err(format!(
                "{label}Could not find oldString in the file. It must match exactly, including whitespace and surrounding context.{}",
                mismatch_hint(body, &old, Some(&new))
            ));
        }
        if found.matches.len() > 1 && !replace_all {
            let sample: Vec<_> = found
                .matches
                .iter()
                .take(5)
                .map(|at| line_number(body, at.start).to_string())
                .collect();
            let more = if found.matches.len() > 5 { ", ..." } else { "" };
            return Err(format!(
                "{label}oldString matches {} places (lines {}{more}). Add surrounding context or set replaceAll to true.",
                found.matches.len(),
                sample.join(", ")
            ));
        }
        let strategy = found.strategy;
        if strategy != MatchStrategy::Exact {
            // The order of the variants is the order in which their notes win.
            loosest = Some(loosest.map_or(strategy, |seen| seen.min(strategy)));
        }
        let take = if replace_all { usize::MAX } else { 1 };
        for &at in found.matches.iter().take(take) {
            if matches!(
                strategy,
                MatchStrategy::BlockAnchor | MatchStrategy::ContextAware
            ) {
                let last = at.end.saturating_sub(1).max(at.start);
                anchored.push(format!(
                    "{}-{}",
                    line_number(body, at.start),
                    line_number(body, body.floor_char_boundary(last))
                ));
            }
            let text = with_endings(&body[at.start..at.end], &found.new_string, at.crlf)
                .ok_or_else(|| {
                    format!(
                        "{label}Mixed line-ending region is too large to align safely; use smaller exact edits."
                    )
                })?;
            selected.push(Selected {
                at,
                text,
                hunk: index,
            });
        }
    }
    selected.sort_by_key(|item| item.at.start);
    for pair in selected.windows(2) {
        if pair[1].at.start < pair[0].at.end {
            return Err(format!(
                "Hunk {} overlaps hunk {}; combine them into one edit.",
                pair[1].hunk + 1,
                pair[0].hunk + 1
            ));
        }
    }
    let mut out = String::with_capacity(body.len());
    let mut cursor = 0;
    for item in &selected {
        out.push_str(&body[cursor..item.at.start]);
        out.push_str(&item.text);
        cursor = item.at.end;
    }
    out.push_str(&body[cursor..]);
    let guessed = !anchored.is_empty();
    let mut notes: Vec<String> = loosest.and_then(note).map(Into::into).into_iter().collect();
    if !anchored.is_empty() {
        notes.push(format!(
            "replaced lines {}, check them",
            anchored.join(", ")
        ));
    }
    let label = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join("; "))
    };
    Ok(Planned {
        body: out,
        count: selected.len(),
        label,
        unit: "replacement(s)",
        guessed,
    })
}
