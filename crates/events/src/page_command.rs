//! What the model sends to the `context` tool.

use fl_proto::check::{count, ensure, len, opt_trimmed, read, trimmed};
use fl_proto::{Issue, Validate, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The block of work in progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivePage {
    pub title: String,
    pub objective: String,
}

/// What a finished block leaves behind.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PageReport {
    pub summary: String,
    pub evidence: Vec<String>,
    pub next: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub findings: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_risks: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
}

str_enum!(PageKind { Summary = "summary", Transcript = "transcript" });

/// Lines of an archived page.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageRead {
    pub page: u64,
    pub kind: Option<PageKind>,
    /// First line, counted from 1.
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

/// Text to look for in archived pages.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageSearch {
    pub query: String,
    pub page: Option<u64>,
    pub limit: Option<u64>,
}

/// A validated command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageCommand {
    Begin(ActivePage),
    /// Without `report` the model summarizes in its own context.
    Compact {
        focus: Option<String>,
        title: Option<String>,
        report: Option<PageReport>,
        final_result: Option<String>,
    },
    Complete {
        title: Option<String>,
        report: PageReport,
        final_result: Option<String>,
    },
    Block(PageReport),
    Rewind {
        summary: String,
        next: String,
        focus: Option<String>,
    },
    List,
    Read(PageRead),
    Search(PageSearch),
}

impl PageCommand {
    /// Reads the arguments of a call. Models send nulls for what they leave out and forget `op`: a
    /// bare summary, focus or title means `compact`.
    pub fn parse(value: Value) -> Result<Self, Issue> {
        read::<RawCommand>(prepared(value))?.checked()
    }

    /// The report the command brings, so that no model has to write a summary.
    pub fn report(&self) -> Option<&PageReport> {
        match self {
            PageCommand::Compact { report, .. } => report.as_ref(),
            PageCommand::Complete { report, .. } | PageCommand::Block(report) => Some(report),
            _ => None,
        }
    }
}

fn prepared(value: Value) -> Value {
    let Value::Object(mut fields) = value else {
        return value;
    };
    fields.retain(|_, field| !field.is_null());
    let bare = fields.get("summary").is_some_and(Value::is_string)
        || fields.keys().all(|key| key == "focus" || key == "title");
    if !fields.contains_key("op") && bare {
        fields.insert("op".to_owned(), "compact".into());
    }
    Value::Object(fields)
}

#[derive(Deserialize)]
#[serde(
    tag = "op",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum RawCommand {
    Begin {
        title: String,
        objective: String,
    },
    Compact {
        focus: Option<String>,
        title: Option<String>,
        summary: Option<String>,
        evidence: Option<Vec<String>>,
        next: Option<String>,
        findings: Option<Vec<String>>,
        open_risks: Option<Vec<String>>,
        result: Option<String>,
        final_result: Option<String>,
    },
    Complete {
        title: Option<String>,
        summary: String,
        evidence: Vec<String>,
        next: String,
        findings: Option<Vec<String>>,
        open_risks: Option<Vec<String>>,
        result: Option<String>,
        final_result: Option<String>,
    },
    Block(PageReport),
    Rewind {
        summary: String,
        next: String,
        focus: Option<String>,
    },
    List {},
    Read(PageRead),
    Search(PageSearch),
}

impl RawCommand {
    fn checked(self) -> Result<PageCommand, Issue> {
        match self {
            RawCommand::Begin { title, objective } => {
                let mut page = ActivePage { title, objective };
                page.validate("")?;
                Ok(PageCommand::Begin(page))
            }
            RawCommand::Compact {
                focus,
                title,
                summary,
                evidence,
                next,
                findings,
                open_risks,
                result,
                final_result,
            } => compact(
                focus,
                title,
                final_result,
                (summary, evidence, next),
                |(summary, evidence, next)| PageReport {
                    summary,
                    evidence,
                    next,
                    findings,
                    open_risks,
                    result,
                },
            ),
            RawCommand::Complete {
                mut title,
                summary,
                evidence,
                next,
                findings,
                open_risks,
                result,
                mut final_result,
            } => {
                let mut report = PageReport {
                    summary,
                    evidence,
                    next,
                    findings,
                    open_risks,
                    result,
                };
                report.validate("")?;
                opt_trimmed(&mut title, 1, 200, "", "title")?;
                opt_trimmed(&mut final_result, 1, 100_000, "", "finalResult")?;
                Ok(PageCommand::Complete {
                    title,
                    report,
                    final_result,
                })
            }
            RawCommand::Block(mut report) => {
                report.validate("")?;
                Ok(PageCommand::Block(report))
            }
            RawCommand::Rewind {
                mut summary,
                mut next,
                mut focus,
            } => {
                trimmed(&mut summary, 1, 8000, "", "summary")?;
                trimmed(&mut next, 1, 4000, "", "next")?;
                opt_trimmed(&mut focus, 1, 2000, "", "focus")?;
                Ok(PageCommand::Rewind {
                    summary,
                    next,
                    focus,
                })
            }
            RawCommand::List {} => Ok(PageCommand::List),
            RawCommand::Read(read) => {
                positive(Some(read.page), u64::MAX, "page")?;
                positive(read.offset, u64::MAX, "offset")?;
                positive(read.limit, 2000, "limit")?;
                Ok(PageCommand::Read(read))
            }
            RawCommand::Search(search) => {
                len(&search.query, 1, 1000, "", "query")?;
                positive(search.page, u64::MAX, "page")?;
                positive(search.limit, 200, "limit")?;
                Ok(PageCommand::Search(search))
            }
        }
    }
}

type ReportCore = (String, Vec<String>, String);

fn compact(
    mut focus: Option<String>,
    mut title: Option<String>,
    mut final_result: Option<String>,
    core: (Option<String>, Option<Vec<String>>, Option<String>),
    report: impl FnOnce(ReportCore) -> PageReport,
) -> Result<PageCommand, Issue> {
    opt_trimmed(&mut focus, 1, 2000, "", "focus")?;
    opt_trimmed(&mut title, 1, 200, "", "title")?;
    opt_trimmed(&mut final_result, 1, 100_000, "", "finalResult")?;
    let mut report = match core {
        (None, None, None) => None,
        (Some(summary), Some(evidence), Some(next)) => Some(report((summary, evidence, next))),
        _ => {
            let message = "Supply either no report fields (to summarize in-context) or all of summary, evidence, and next.";
            return Err(Issue::at("", "", message));
        }
    };
    report.validate("")?;
    Ok(PageCommand::Compact {
        focus,
        title,
        report,
        final_result,
    })
}

fn positive(value: Option<u64>, max: u64, key: &str) -> Result<(), Issue> {
    let fits = value.is_none_or(|value| (1..=max).contains(&value));
    let limit = if max == u64::MAX {
        String::new()
    } else {
        format!(" of at most {max}")
    };
    ensure(fits, "", key, &format!("Expected a positive number{limit}"))
}

/// Trims each text and checks the size of the list and of its texts.
pub(crate) fn trimmed_list(
    items: &mut [String],
    sizes: (usize, usize),
    max: usize,
    path: &str,
    key: &str,
) -> Result<(), Issue> {
    count(items.len(), sizes.0, sizes.1, path, key)?;
    items
        .iter_mut()
        .try_for_each(|item| trimmed(item, 1, max, path, key))
}

impl Validate for ActivePage {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        trimmed(&mut self.title, 1, 200, path, "title")?;
        trimmed(&mut self.objective, 1, 2000, path, "objective")
    }
}

impl Validate for PageReport {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        trimmed(&mut self.summary, 1, 8000, path, "summary")?;
        trimmed_list(&mut self.evidence, (1, 20), 2000, path, "evidence")?;
        trimmed(&mut self.next, 1, 4000, path, "next")?;
        trimmed_list(
            self.findings.as_deref_mut().unwrap_or_default(),
            (0, 30),
            12_000,
            path,
            "findings",
        )?;
        trimmed_list(
            self.open_risks.as_deref_mut().unwrap_or_default(),
            (0, 20),
            2000,
            path,
            "openRisks",
        )?;
        opt_trimmed(&mut self.result, 1, 100_000, path, "result")
    }
}
