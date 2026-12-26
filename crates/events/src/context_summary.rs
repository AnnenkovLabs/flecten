//! Structured state that continues a chat after a compaction.

use fl_proto::check::{ensure, join, strings};
use fl_proto::{Issue, Validate, parsed};
use serde::{Deserialize, Serialize};

use crate::page_command::{ActivePage, PageReport};

/// The model's summary of the page, one text per question.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryFields {
    pub changed: String,
    pub r#where: String,
    pub rules: String,
    pub next: String,
    pub risks: String,
}

/// The latest completed block in full; the fields above may be cut.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageCheckpoint {
    pub summary: String,
    pub evidence: Vec<String>,
    pub next: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub findings: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_risks: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_result: Option<String>,
}

impl PageCheckpoint {
    pub fn new(report: PageReport, final_result: Option<String>) -> Self {
        let PageReport {
            summary,
            evidence,
            next,
            findings,
            open_risks,
            result,
        } = report;
        Self {
            summary,
            evidence,
            next,
            findings,
            open_risks,
            result,
            final_result,
        }
    }
}

/// Markdown is a view of it, never a source for another summary.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSummary {
    pub page: u64,
    pub fields: SummaryFields,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_mcp_tools: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<PageCheckpoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_request: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_request: Option<String>,
    /// An unfinished block survives an emergency compaction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_page: Option<ActivePage>,
}

impl Validate for PageCheckpoint {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let Self {
            summary,
            evidence,
            next,
            findings,
            open_risks,
            result,
            final_result,
        } = std::mem::take(self);
        let mut report = PageReport {
            summary,
            evidence,
            next,
            findings,
            open_risks,
            result,
        };
        report.validate(path)?;
        *self = Self::new(report, final_result);
        Ok(())
    }
}

impl Validate for ContextSummary {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        strings(
            self.active_mcp_tools.as_deref().unwrap_or_default(),
            128,
            1,
            256,
            path,
            "activeMcpTools",
        )?;
        self.checkpoint.validate(&join(path, "checkpoint"))?;
        let named = |page: &ActivePage| !page.title.is_empty() && !page.objective.is_empty();
        ensure(
            self.active_page.as_ref().is_none_or(named),
            path,
            "activePage",
            "Too short: expected at least 1 characters",
        )
    }
}

parsed!(ContextSummary);
