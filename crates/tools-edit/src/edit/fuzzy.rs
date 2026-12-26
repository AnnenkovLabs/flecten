//! The last resorts: spacing, escapes, blank edges and blocks known by their first and last line.

use fl_base::strings::{is_space, trim};

use super::matching::{Line, Match, MatchStrategy, exact_matches, line_range, needle, scan};

/// A single candidate between its anchors needs this much similarity of the lines inside.
const SINGLE_ANCHOR_SIMILARITY: f64 = 0.35;
const MULTI_ANCHOR_SIMILARITY: f64 = 0.5;

fn collapse_spaces(line: &str) -> String {
    let words: Vec<_> = trim(line)
        .split([' ', '\t'])
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

pub(super) fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(char) = chars.next() {
        let mapped = (char == '\\')
            .then(|| match chars.peek() {
                Some('n') => Some('\n'),
                Some('t') => Some('\t'),
                Some(&next @ ('"' | '\'' | '\\')) => Some(next),
                _ => None,
            })
            .flatten();
        if mapped.is_some() {
            chars.next();
        }
        out.push(mapped.unwrap_or(char));
    }
    out
}

fn levenshtein(a: &[u16], b: &[u16]) -> usize {
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for (i, left) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, right) in b.iter().enumerate() {
            let replaced = previous[j] + usize::from(left != right);
            current[j + 1] = replaced.min(previous[j + 1] + 1).min(current[j] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

/// Blocks in which every line reads the same as the wanted one under `form`.
fn alike(
    body: &str,
    lines: &[Line<'_>],
    wanted: &[&str],
    trailing: bool,
    form: impl Fn(&str) -> String,
) -> Vec<Match> {
    let formed: Vec<_> = wanted.iter().map(|line| form(line)).collect();
    let found = scan(body, lines, formed.len(), trailing, |block| {
        block
            .iter()
            .zip(&formed)
            .all(|(line, wanted)| form(line.text) == *wanted)
            .then_some(())
    });
    found.into_iter().map(|(range, ())| range).collect()
}

fn whitespace(body: &str, lines: &[Line<'_>], old: &str) -> Vec<Match> {
    let (wanted, trailing) = needle(old);
    if wanted.iter().all(|line| trim(line).is_empty()) {
        return Vec::new();
    }
    alike(body, lines, &wanted, trailing, collapse_spaces)
}

fn escaped(body: &str, lines: &[Line<'_>], old: &str) -> Vec<Match> {
    let plain = unescape(old);
    if plain != old {
        let direct = exact_matches(body, &plain);
        if !direct.is_empty() {
            return direct;
        }
    }
    let (wanted, trailing) = needle(old);
    alike(body, lines, &wanted, trailing, unescape)
}

fn trimmed_boundary(body: &str, lines: &[Line<'_>], old: &str) -> Vec<Match> {
    let (all, trailing) = needle(old);
    let filled = |line: &&str| !trim(line).is_empty();
    let (Some(start), Some(last)) = (all.iter().position(filled), all.iter().rposition(filled))
    else {
        return Vec::new();
    };
    let end = last + 1;
    if start == 0 && end == all.len() {
        return Vec::new();
    }
    alike(
        body,
        lines,
        &all[start..end],
        trailing && end == all.len(),
        |line| line.trim_end_matches(is_space).to_owned(),
    )
}

/// The wanted lines of a block of three or more whose first and last line say something.
fn anchored(old: &str) -> Option<(Vec<&str>, bool)> {
    let (mut wanted, trailing) = needle(old);
    for line in &mut wanted {
        *line = trim(line);
    }
    let ends = wanted.first().zip(wanted.last());
    let usable = wanted.len() >= 3 && ends.is_some_and(|(a, b)| !a.is_empty() && !b.is_empty());
    usable.then_some((wanted, trailing))
}

fn has_anchors(block: &[Line<'_>], wanted: &[&str]) -> bool {
    let ends = block.first().zip(block.last());
    ends.is_some_and(|(first, last)| {
        Some(&trim(first.text)) == wanted.first() && Some(&trim(last.text)) == wanted.last()
    })
}

fn inside<'a, 'b>(
    block: &'a [Line<'b>],
    wanted: &'a [&'b str],
) -> impl Iterator<Item = (&'b str, &'b str)> + 'a {
    let inner = 1..wanted.len() - 1;
    block[inner.clone()]
        .iter()
        .zip(&wanted[inner])
        .map(|(line, wanted)| (trim(line.text), *wanted))
}

fn context_aware(body: &str, lines: &[Line<'_>], old: &str) -> Vec<Match> {
    let Some((wanted, trailing)) = anchored(old) else {
        return Vec::new();
    };
    let found = scan(body, lines, wanted.len(), trailing, |block| {
        if !has_anchors(block, &wanted) {
            return None;
        }
        let compared: Vec<_> = inside(block, &wanted)
            .filter(|(actual, expected)| !(actual.is_empty() && expected.is_empty()))
            .collect();
        let same = compared.iter().filter(|(a, b)| a == b).count();
        (same * 2 >= compared.len()).then_some(())
    });
    found.into_iter().map(|(range, ())| range).collect()
}

fn similarity(block: &[Line<'_>], wanted: &[&str]) -> f64 {
    let total: f64 = inside(block, wanted)
        .map(|(actual, expected)| {
            let a: Vec<u16> = actual.encode_utf16().collect();
            let b: Vec<u16> = expected.encode_utf16().collect();
            match a.len().max(b.len()) {
                0 => 1.0,
                longest => 1.0 - levenshtein(&a, &b) as f64 / longest as f64,
            }
        })
        .sum();
    total / (wanted.len() - 2) as f64
}

fn block_anchor(body: &str, lines: &[Line<'_>], old: &str) -> Vec<Match> {
    let Some((wanted, trailing)) = anchored(old) else {
        return Vec::new();
    };
    // Only blocks of the same length, so that no line inside is dropped unseen.
    let candidates: Vec<usize> = lines
        .windows(wanted.len())
        .enumerate()
        .filter(|(_, block)| has_anchors(block, &wanted))
        .map(|(at, _)| at)
        .collect();
    let threshold = if candidates.len() == 1 {
        SINGLE_ANCHOR_SIMILARITY
    } else {
        MULTI_ANCHOR_SIMILARITY
    };
    candidates
        .into_iter()
        .filter(|&at| similarity(&lines[at..at + wanted.len()], &wanted) >= threshold)
        .filter_map(|at| line_range(body, lines, at, wanted.len(), trailing))
        .collect()
}

pub(super) fn find(
    body: &str,
    lines: &[Line<'_>],
    old: &str,
    replace_all: bool,
) -> Option<(Vec<Match>, MatchStrategy)> {
    type Stage = fn(&str, &[Line<'_>], &str) -> Vec<Match>;
    let stages: [(Stage, MatchStrategy); 5] = [
        (whitespace, MatchStrategy::Whitespace),
        (escaped, MatchStrategy::Escape),
        (trimmed_boundary, MatchStrategy::TrimmedBoundary),
        (context_aware, MatchStrategy::ContextAware),
        (block_anchor, MatchStrategy::BlockAnchor),
    ];
    // A guess by anchors is never applied to every place.
    let used = if replace_all { 3 } else { stages.len() };
    stages[..used].iter().find_map(|(stage, strategy)| {
        let matches = stage(body, lines, old);
        (!matches.is_empty()).then_some((matches, *strategy))
    })
}
