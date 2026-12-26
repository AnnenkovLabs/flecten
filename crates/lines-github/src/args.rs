//! The arguments of the `github` tool.

use fl_base::{Error, Result};
use serde::Deserialize;

use crate::alerts::AlertKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Operation {
    Search,
    Issue,
    Pull,
    Diff,
    Checks,
    Log,
    Pulls,
    Workflow,
    Alerts,
    Release,
    Rules,
    Labels,
    Files,
    Reply,
    Check,
    Push,
    OpenPr,
    Describe,
    Review,
    Rerun,
    Ready,
    UpdateBranch,
    RequestReviewers,
    Close,
    Reopen,
    IssueCreate,
    IssueEdit,
    ReleaseDraft,
    ReleasePublish,
    DismissAlert,
    Merge,
}

impl Operation {
    pub fn reads(self, a: &Args) -> bool {
        use Operation::*;
        matches!(
            self,
            Search
                | Issue
                | Pull
                | Diff
                | Checks
                | Log
                | Pulls
                | Workflow
                | Alerts
                | Release
                | Rules
                | Files
        ) || (self == Labels && a.labels.is_none())
    }

    pub fn writes(self) -> bool {
        use Operation::*;
        matches!(
            self,
            Review
                | Rerun
                | Ready
                | UpdateBranch
                | RequestReviewers
                | Close
                | Reopen
                | IssueCreate
                | IssueEdit
                | ReleaseDraft
                | ReleasePublish
                | DismissAlert
                | Merge
        )
    }

    /// What the operation cannot do without besides `repo`, checked before anyone is asked.
    pub fn needs(self) -> &'static [&'static [&'static str]] {
        use Operation::*;
        match self {
            Search => &[&["query"]],
            Issue | Pull | Diff | Ready | UpdateBranch | Close | Reopen | IssueEdit => {
                &[&["number"]]
            }
            Checks => &[&["ref"]],
            Log => &[&["job"]],
            Reply | Describe => &[&["number"], &["body"]],
            Check => &[&["sha"], &["name"], &["status"]],
            Push => &[&["project"], &["sandboxId"]],
            OpenPr => &[&["project"], &["sandboxId"], &["title"]],
            Review => &[&["number"], &["verdict"]],
            Rerun => &[&["run"]],
            RequestReviewers => &[&["number"], &["reviewers", "teams"]],
            IssueCreate => &[&["title"]],
            ReleaseDraft | ReleasePublish => &[&["tag"]],
            DismissAlert => &[&["kind"], &["number"], &["reason"]],
            Merge => &[&["number", "numbers"]],
            Pulls | Workflow | Alerts | Release | Rules | Labels | Files => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Verdict {
    Approve,
    RequestChanges,
    Comment,
}

impl Verdict {
    pub fn name(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::RequestChanges => "request_changes",
            Self::Comment => "comment",
        }
    }
    pub fn event(self) -> &'static str {
        match self {
            Self::Approve => "APPROVE",
            Self::RequestChanges => "REQUEST_CHANGES",
            Self::Comment => "COMMENT",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct InlineComment {
    pub path: String,
    pub line: i64,
    pub start_line: Option<i64>,
    pub body: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Args {
    pub operation: Operation,
    pub repo: Option<String>,
    pub query: Option<String>,
    pub number: Option<i64>,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    pub job: Option<i64>,
    pub body: Option<String>,
    pub sha: Option<String>,
    pub name: Option<String>,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub labels: Option<Vec<String>>,
    pub project: Option<String>,
    #[serde(rename = "sandboxId")]
    pub sandbox_id: Option<String>,
    pub branch: Option<String>,
    pub closes: Option<i64>,
    pub author: Option<String>,
    pub path: Option<String>,
    pub kind: Option<AlertKind>,
    pub run: Option<i64>,
    pub numbers: Option<Vec<i64>>,
    pub method: Option<String>,
    pub verdict: Option<Verdict>,
    pub comments: Option<Vec<InlineComment>>,
    pub reviewers: Option<Vec<String>>,
    pub teams: Option<Vec<String>>,
    pub assignees: Option<Vec<String>>,
    pub reason: Option<String>,
    pub tag: Option<String>,
}

/// A field that has to be there and not empty.
pub(crate) fn need<T: PartialEq + Default>(value: Option<T>, name: &str) -> Result<T> {
    value
        .filter(|value| *value != T::default())
        .ok_or_else(|| Error::invalid(format!("Give {name}.")))
}
