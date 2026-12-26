//! Where a finding is shown and what a set of findings scores. Code decides it, never a model.

use std::collections::HashSet;

use crate::review::{ReviewMode, ReviewSeverity, ReviewTriage};
use crate::review_run::{ReviewFinding, ReviewVerdict, ReviewVerification};

/// What one finding of a severity costs.
pub fn severity_points(severity: ReviewSeverity) -> u32 {
    match severity {
        ReviewSeverity::Critical => 40,
        ReviewSeverity::High => 15,
        ReviewSeverity::Medium => 5,
        ReviewSeverity::Low => 1,
    }
}

/// How a finding stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindingStanding {
    Finding,
    Question,
    Weak,
    Refuted,
    Dismissed,
}

/// Decided from verification, confidence and triage.
pub fn finding_standing(finding: &ReviewFinding, mode: ReviewMode) -> FindingStanding {
    if matches!(
        finding.triage,
        ReviewTriage::Wrong | ReviewTriage::Intended | ReviewTriage::Later
    ) {
        return FindingStanding::Dismissed;
    }
    match finding.verification {
        ReviewVerification::Refuted => FindingStanding::Refuted,
        ReviewVerification::Confirmed => FindingStanding::Finding,
        ReviewVerification::Unresolved | ReviewVerification::Duplicate => FindingStanding::Question,
        ReviewVerification::Unverified => {
            let serious = matches!(
                finding.severity,
                ReviewSeverity::Critical | ReviewSeverity::High
            );
            let confident = finding.confidence >= 50.0;
            match mode {
                ReviewMode::Single if finding.confidence >= 75.0 => FindingStanding::Finding,
                ReviewMode::Single if confident && serious => FindingStanding::Question,
                ReviewMode::Single => FindingStanding::Weak,
                _ if confident => FindingStanding::Question,
                _ => FindingStanding::Weak,
            }
        }
    }
}

/// Different models raised it independently: the only agreement that raises standing.
pub fn cross_model(finding: &ReviewFinding) -> bool {
    finding
        .sources
        .iter()
        .map(|source| source.model.as_str())
        .collect::<HashSet<_>>()
        .len()
        > 1
}

/// Only a confirmed critical finding blocks.
fn verdict_of(severity: ReviewSeverity, confirmed: bool) -> ReviewVerdict {
    match severity {
        ReviewSeverity::Critical if confirmed => ReviewVerdict::Blocking,
        ReviewSeverity::Critical | ReviewSeverity::High => ReviewVerdict::Attention,
        _ => ReviewVerdict::Minor,
    }
}

/// The score (0 to 100) and verdict. An open question costs half and never blocks, but it is not
/// a clean result either.
pub fn score_findings(findings: &[ReviewFinding], mode: ReviewMode) -> (u32, ReviewVerdict) {
    let mut cost = 0.0;
    let mut verdict = ReviewVerdict::Clean;
    for finding in findings {
        let confirmed = match finding_standing(finding, mode) {
            FindingStanding::Finding => true,
            FindingStanding::Question => false,
            _ => continue,
        };
        let weight = finding.confidence / 100.0 * if cross_model(finding) { 1.2 } else { 1.0 };
        cost += f64::from(severity_points(finding.severity))
            * weight
            * if confirmed { 1.0 } else { 0.5 };
        verdict = verdict.max(verdict_of(finding.severity, confirmed));
    }
    let score = (100.0 - cost + 0.5).floor().max(0.0) as u32;
    (score, verdict)
}
