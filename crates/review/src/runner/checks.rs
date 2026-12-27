//! Deterministic checks of one finding a reviewer reported. Nothing here asks a model.

use fl_base::strings::trim;
use fl_base::utf16;
use fl_proto_services::review::{ReviewSeverity, ReviewTriage};
use fl_proto_services::review_run::{ReviewFinding, ReviewSource, ReviewVerification};

use crate::scope::diff::OldLines;
use crate::text::squash;

const CONFIDENCE_ANCHORS: [f64; 5] = [0.0, 25.0, 50.0, 75.0, 100.0];
const MAX_RANGE: u64 = 40;
const NEAR: usize = 30;
const QUOTE_LINES: usize = 3;
const MIN_QUOTE: usize = 6;
const MAX_EVIDENCE: usize = 600;

/// One finding as reported, before anything is checked.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub title: String,
    pub severity: ReviewSeverity,
    pub confidence: f64,
    pub file: String,
    pub start_line: f64,
    pub end_line: Option<f64>,
    pub evidence: String,
    pub body: String,
    pub suggestion: Option<String>,
    pub pre_existing: bool,
    pub lens: String,
    pub reviewer: String,
    pub model: String,
}

/// The file a candidate names.
#[derive(Debug, Clone, Default)]
pub struct CheckedFile<'a> {
    /// Its lines; `None` when it does not exist or cannot be read.
    pub lines: Option<&'a [String]>,
    /// Changed line ranges of a change target; `None` when every line counts.
    pub changed: Option<&'a [(u64, u64)]>,
    /// The target is a change that did not touch this file.
    pub outside_change: bool,
    /// What the change replaced, for a quote of a removed line.
    pub old: &'a [OldLines],
}

/// Why a candidate is not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dropped {
    Empty,
    NoFile,
    NoConfidence,
}

/// Snaps a reported confidence to the nearest anchor; a 0..1 scale is read as a fraction.
pub fn snap_confidence(value: f64) -> f64 {
    let scaled = if value > 0.0 && value <= 1.0 {
        value * 100.0
    } else {
        value
    };
    CONFIDENCE_ANCHORS.into_iter().fold(0.0, |best, anchor| {
        if (anchor - scaled).abs() < (best - scaled).abs() {
            anchor
        } else {
            best
        }
    })
}

pub(crate) fn normalize_path(path: &str) -> String {
    let slashed = trim(path).replace('\\', "/");
    let mut clean = slashed.as_str();
    while let Some(rest) = clean.strip_prefix("./") {
        clean = rest;
    }
    clean.to_owned()
}

fn clamp_line(value: f64, total: u64) -> u64 {
    let line = if value.is_finite() {
        value.trunc()
    } else {
        1.0
    };
    (line.max(1.0) as u64).min(total)
}

/// Up to three non-empty quoted lines, squashed. Too short a quote proves nothing.
fn quote_lines(evidence: &str) -> Vec<String> {
    let lines: Vec<String> = evidence
        .split('\n')
        .map(squash)
        .filter(|line| !line.is_empty())
        .take(QUOTE_LINES)
        .collect();
    let total: usize = lines.iter().map(|line| utf16::len(line)).sum();
    if total < MIN_QUOTE { Vec::new() } else { lines }
}

fn evidence_text(evidence: &str) -> String {
    let lines: Vec<&str> = evidence
        .split('\n')
        .map(str::trim_end)
        .filter(|line| !trim(line).is_empty())
        .take(QUOTE_LINES)
        .collect();
    utf16::head(&lines.join("\n"), MAX_EVIDENCE).to_owned()
}

/// 0-based line where the quote starts, searching near the cited line first.
fn anchor_quote(flat: &[String], quote: &[String], near: usize) -> Option<usize> {
    if quote.is_empty() {
        return None;
    }
    let matches = |at: usize| {
        quote.iter().enumerate().all(|(offset, part)| {
            flat.get(at + offset)
                .is_some_and(|line| line.contains(part.as_str()))
        })
    };
    (0..=NEAR)
        .flat_map(|distance| [near.checked_sub(distance), near.checked_add(distance)])
        .flatten()
        .find(|&at| matches(at))
        .or_else(|| (0..flat.len()).find(|&at| matches(at)))
}

/// The line of the current file where a quote of removed code stood, the closest to the cited one.
fn anchor_removed(old: &[OldLines], quote: &[String], near: u64) -> Option<u64> {
    old.iter()
        .filter_map(|hunk| {
            let flat: Vec<String> = hunk.lines.iter().map(|line| squash(line)).collect();
            hunk.at.get(anchor_quote(&flat, quote, 0)?).copied()
        })
        .min_by_key(|line| line.abs_diff(near))
}

/// Whether the quote names one place of the file, so that it says which code a finding is about.
pub(crate) fn quoted_once(lines: &[String], evidence: &str) -> bool {
    let quote = quote_lines(evidence);
    let flat: Vec<String> = lines.iter().map(|line| squash(line)).collect();
    let starts = |at: &usize| {
        quote.iter().enumerate().all(|(offset, part)| {
            flat.get(at + offset)
                .is_some_and(|line| line.contains(part.as_str()))
        })
    };
    !quote.is_empty() && (0..flat.len()).filter(starts).take(2).count() == 1
}

/// The file exists, the range is inside it, the quote is re-anchored and the overlap with changed
/// lines is computed. A quote that cannot be found caps confidence at 50.
pub fn check_candidate(
    id: String,
    raw: &Candidate,
    file: &CheckedFile<'_>,
) -> Result<ReviewFinding, Dropped> {
    let title = trim(&raw.title);
    let body = trim(&raw.body);
    if title.is_empty() || body.is_empty() {
        return Err(Dropped::Empty);
    }
    let lines = file.lines.ok_or(Dropped::NoFile)?;
    let mut confidence = snap_confidence(raw.confidence);
    if confidence == 0.0 {
        return Err(Dropped::NoConfidence);
    }
    let total = (lines.len() as u64).max(1);
    let mut start = clamp_line(raw.start_line, total);
    let mut end = clamp_line(raw.end_line.unwrap_or(raw.start_line), total).max(start);
    end = end.min(start + MAX_RANGE);
    let quote = quote_lines(&raw.evidence);
    let flat: Vec<String> = lines.iter().map(|line| squash(line)).collect();
    let at = anchor_quote(&flat, &quote, start as usize - 1);
    let mut anchored = at.is_some();
    match at {
        Some(at) => {
            let first = at as u64 + 1;
            let last = first + quote.len() as u64 - 1;
            if first < start || last > end {
                let span = end - start;
                start = first;
                end = total.min(last.max(first + span));
            }
        }
        None => match anchor_removed(file.old, &quote, start) {
            Some(line) => {
                anchored = true;
                start = line.min(total);
                end = start;
            }
            None => confidence = confidence.min(50.0),
        },
    }
    let in_change = !file.outside_change
        && file.changed.is_none_or(|ranges| {
            ranges.is_empty()
                || ranges
                    .iter()
                    .any(|&(from, to)| start <= to + 1 && end + 1 >= from)
        });
    Ok(ReviewFinding {
        id,
        title: title.to_owned(),
        severity: raw.severity,
        confidence,
        file: normalize_path(&raw.file),
        start_line: start,
        end_line: end,
        evidence: evidence_text(&raw.evidence),
        body: body.to_owned(),
        suggestion: raw
            .suggestion
            .as_deref()
            .map(trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        pre_existing: raw.pre_existing || !in_change,
        lens: raw.lens.clone(),
        sources: vec![ReviewSource {
            reviewer: raw.reviewer.clone(),
            model: raw.model.clone(),
        }],
        anchored,
        in_change,
        verification: ReviewVerification::Unverified,
        verification_reason: None,
        duplicate_of: None,
        triage: ReviewTriage::Open,
    })
}
