//! Deduplicates findings and puts them in display order.

use fl_base::strings::locale_compare;
use fl_proto_services::review::ReviewSeverity;
use fl_proto_services::review_run::{ReviewFinding, ReviewVerification};

use crate::text::{similarity, squash, word_set};

const NEAR_LINES: u64 = 3;
const SAME_CAUSE: f64 = 0.45;
const SAME_CAUSE_WITH_QUOTE: f64 = 0.2;

fn rank(finding: &ReviewFinding) -> f64 {
    let verification = match finding.verification {
        ReviewVerification::Confirmed => 4,
        ReviewVerification::Unresolved => 3,
        ReviewVerification::Unverified => 2,
        ReviewVerification::Duplicate => 1,
        ReviewVerification::Refuted => 0,
    };
    let severity = match finding.severity {
        ReviewSeverity::Critical => 3,
        ReviewSeverity::High => 2,
        ReviewSeverity::Medium => 1,
        ReviewSeverity::Low => 0,
    };
    f64::from(verification * 10_000 + severity * 1000)
        + finding.confidence * 2.0
        + f64::from(u8::from(finding.anchored))
}

fn first_quote(finding: &ReviewFinding) -> String {
    squash(finding.evidence.split('\n').next().unwrap_or_default())
}

fn same_place(left: &ReviewFinding, right: &ReviewFinding) -> bool {
    left.file == right.file
        && left.start_line <= right.end_line + NEAR_LINES
        && right.start_line <= left.end_line + NEAR_LINES
}

/// Same place and same root cause. Two different defects on one line stay separate.
fn same_cause(left: &ReviewFinding, right: &ReviewFinding) -> bool {
    if !same_place(left, right) {
        return false;
    }
    let words = similarity(
        &word_set(&format!("{} {}", left.title, left.body)),
        &word_set(&format!("{} {}", right.title, right.body)),
    );
    let quote = first_quote(left);
    let same_quote = !quote.is_empty() && quote == first_quote(right);
    words
        >= if same_quote {
            SAME_CAUSE_WITH_QUOTE
        } else {
            SAME_CAUSE
        }
}

/// Pairs that code could not tell apart from one defect told in other words: the same place, raised
/// by different reviewers. The places in `findings`, the stronger one first.
pub(super) fn doubtful_pairs(findings: &[ReviewFinding]) -> Vec<(usize, usize)> {
    let is_live = |finding: &ReviewFinding| finding.verification != ReviewVerification::Refuted;
    // One reviewer that raises two findings at one place means two defects.
    let shares_reviewer = |left: &ReviewFinding, right: &ReviewFinding| {
        let mut names = left.sources.iter().map(|source| &source.reviewer);
        names.any(|name| right.sources.iter().any(|source| source.reviewer == *name))
    };
    let mut pairs = Vec::new();
    for (at, left) in findings.iter().enumerate() {
        for (after, right) in findings.iter().enumerate().skip(at + 1) {
            if is_live(left)
                && is_live(right)
                && same_place(left, right)
                && !shares_reviewer(left, right)
            {
                pairs.push((at, after));
            }
        }
    }
    pairs
}

pub(super) fn absorb(survivor: &mut ReviewFinding, other: &ReviewFinding) {
    for source in &other.sources {
        if !survivor.sources.contains(source) {
            survivor.sources.push(source.clone());
        }
    }
}

/// The worst and the surest first, then by place.
pub fn order_findings(findings: &[ReviewFinding]) -> Vec<ReviewFinding> {
    let mut ordered = findings.to_vec();
    ordered.sort_by(|a, b| {
        rank(b)
            .total_cmp(&rank(a))
            .then_with(|| locale_compare(&a.file, &b.file))
            .then(a.start_line.cmp(&b.start_line))
    });
    ordered
}

/// Duplicates named by a verifier fold into their survivor; the rest merge by place and cause.
/// Refuted findings never merge into live ones.
pub fn merge_findings(findings: &[ReviewFinding]) -> Vec<ReviewFinding> {
    let mut pool = findings.to_vec();
    let mut keep = vec![true; pool.len()];
    for index in 0..pool.len() {
        if pool[index].verification != ReviewVerification::Duplicate {
            continue;
        }
        let survivor = pool[index]
            .duplicate_of
            .as_ref()
            .and_then(|id| pool.iter().position(|finding| finding.id == *id));
        match survivor {
            Some(at) if at != index && pool[at].verification != ReviewVerification::Duplicate => {
                keep[index] = false;
                if pool[at].verification != ReviewVerification::Refuted {
                    let other = pool[index].clone();
                    absorb(&mut pool[at], &other);
                }
            }
            _ => pool[index].verification = ReviewVerification::Unresolved,
        }
    }
    let live: Vec<ReviewFinding> = pool
        .into_iter()
        .zip(keep)
        .filter_map(|(finding, keep)| keep.then_some(finding))
        .collect();
    let mut heads: Vec<ReviewFinding> = Vec::new();
    for finding in order_findings(&live) {
        let refuted = finding.verification == ReviewVerification::Refuted;
        let head = heads.iter_mut().find(|head| {
            (head.verification == ReviewVerification::Refuted) == refuted
                && same_cause(head, &finding)
        });
        match head {
            Some(head) => absorb(head, &finding),
            None => heads.push(finding),
        }
    }
    heads
}
