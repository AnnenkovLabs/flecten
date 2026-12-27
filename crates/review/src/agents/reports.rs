//! What review agents return. They accept what models commonly send; the engine normalizes it.

use fl_proto_services::review::ReviewSeverity;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportedFinding {
    pub title: String,
    pub severity: String,
    pub confidence: f64,
    pub file: String,
    pub start_line: f64,
    pub end_line: Option<f64>,
    pub evidence: String,
    pub body: String,
    pub suggestion: Option<String>,
    pub pre_existing: Option<bool>,
    pub lens: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Unread {
    pub file: String,
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReviewerOutput {
    #[serde(default)]
    pub findings: Vec<ReportedFinding>,
    #[serde(default)]
    pub reviewed: Vec<String>,
    #[serde(default)]
    pub skipped: Vec<Unread>,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DecisionEvidence {
    pub file: String,
    pub start_line: f64,
    pub end_line: Option<f64>,
    pub quote: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Decision {
    pub id: String,
    pub decision: String,
    pub reason: String,
    pub duplicate_of: Option<String>,
    pub severity: Option<String>,
    pub evidence: Option<DecisionEvidence>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct VerifierOutput {
    #[serde(default)]
    pub decisions: Vec<Decision>,
}

/// Two findings that are one defect.
#[derive(Debug, Deserialize)]
pub(crate) struct SamePair {
    pub first: String,
    pub second: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SameOutput {
    #[serde(default)]
    pub same: Vec<SamePair>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct JudgeOutput {
    pub summary: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SuggestedArea {
    pub title: String,
    pub paths: Vec<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SuggestedLens {
    pub title: String,
    pub instructions: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SuggestedSession {
    pub session_id: String,
    pub title: Option<String>,
    pub verify: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SuggestOutput {
    #[serde(default)]
    pub areas: Vec<SuggestedArea>,
    #[serde(default)]
    pub lenses: Vec<SuggestedLens>,
    #[serde(default)]
    pub sessions: Vec<SuggestedSession>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct BriefOutput {
    #[serde(default)]
    pub paths: Vec<String>,
}

/// Reads a severity word; an unknown one lands on medium.
pub(crate) fn to_severity(value: &str) -> ReviewSeverity {
    use ReviewSeverity::{Critical, High, Low, Medium};
    match fl_base::strings::trim(value).to_lowercase().as_str() {
        "critical" | "blocker" | "severe" => Critical,
        "high" | "major" | "important" => High,
        "low" | "minor" | "trivial" | "info" | "nit" => Low,
        _ => Medium,
    }
}
