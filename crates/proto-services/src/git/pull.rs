//! Pull requests.

use fl_proto::check::{ensure, join, len, opt_len, trimmed, url};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

str_enum!(PullState { Open = "open", Merged = "merged", Closed = "closed" });
str_enum!(PullChecks { None = "none", Pending = "pending", Passing = "passing", Failing = "failing" });
str_enum!(PullReviewState {
    None = "none", Required = "required", Approved = "approved",
    ChangesRequested = "changes_requested",
});
str_enum!(PullMergeState {
    Clean = "clean", Conflicting = "conflicting", Behind = "behind", Blocked = "blocked",
    Unknown = "unknown",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pull {
    /// `owner/name` of the repository the pull request is opened in.
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub author: String,
    pub state: PullState,
    pub draft: bool,
    pub head: String,
    pub head_sha: String,
    pub base: String,
    pub checks: PullChecks,
    pub review: PullReviewState,
    pub merge: PullMergeState,
    pub unresolved: u64,
    pub insertions: u64,
    pub deletions: u64,
    pub updated_at: String,
}

str_enum!(PullCheckState {
    Pending = "pending", Passed = "passed", Failed = "failed", Skipped = "skipped",
    ActionRequired = "action_required",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullCheck {
    pub id: String,
    pub name: String,
    pub state: PullCheckState,
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullComment {
    pub id: String,
    pub author: String,
    pub bot: bool,
    pub body: String,
    pub url: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullThread {
    pub id: String,
    pub path: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub line: Option<u64>,
    pub resolved: bool,
    pub outdated: bool,
    /// The lines of the diff the thread was written against.
    pub hunk: String,
    pub comments: Vec<PullComment>,
}

str_enum!(PullVerdict {
    Approved = "approved", ChangesRequested = "changes_requested", Commented = "commented",
    Dismissed = "dismissed",
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullReview {
    #[serde(flatten)]
    pub comment: PullComment,
    pub verdict: PullVerdict,
}

str_enum!(MergeMethod { Squash = "squash", Merge = "merge", Rebase = "rebase" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullDetail {
    pub pull: Pull,
    pub body: String,
    pub labels: Vec<String>,
    pub reviewers: Vec<String>,
    pub checks: Vec<PullCheck>,
    pub threads: Vec<PullThread>,
    pub reviews: Vec<PullReview>,
    pub comments: Vec<PullComment>,
    /// Allowed by the repository, the one to offer first in front.
    pub methods: Vec<MergeMethod>,
    pub can_write: bool,
    pub auto_merge: bool,
    /// GitHub holds more than what was read.
    pub truncated: bool,
}

/// One change of a pull request made by the person in the panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullAct {
    #[serde(rename = "sessionId", skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub number: u64,
    #[serde(flatten)]
    pub operation: PullOperation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum PullOperation {
    Merge {
        method: MergeMethod,
        /// The head the person saw; the merge is refused when it moved.
        #[serde(rename = "headSha")]
        head_sha: String,
        /// Merge by itself once the requirements are met.
        #[serde(skip_serializing_if = "Option::is_none")]
        auto: Option<bool>,
    },
    Ready,
    Draft,
    Close,
    Reopen,
    CancelAutoMerge,
    UpdateBranch,
    Rerun {
        #[serde(skip_serializing_if = "Option::is_none")]
        check: Option<String>,
    },
    Comment {
        body: String,
    },
    Reply {
        #[serde(rename = "threadId")]
        thread_id: String,
        body: String,
    },
    Resolve {
        #[serde(rename = "threadId")]
        thread_id: String,
        resolved: bool,
    },
}

/// What the last wake told the agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullNews {
    pub at: String,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullLink {
    pub pull: Pull,
    pub watching: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub news: Option<PullNews>,
}

impl Validate for Pull {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.number > 0,
            path,
            "number",
            "Expected a positive number",
        )?;
        url(&mut self.url, path, "url").map(drop)
    }
}

impl Validate for PullDetail {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.pull.validate(&join(path, "pull"))?;
        let lines = self.threads.iter().all(|thread| thread.line != Some(0));
        ensure(lines, path, "threads", "Expected a positive number")
    }
}

impl Validate for PullAct {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.session_id, 1, usize::MAX, path, "sessionId")?;
        ensure(
            self.number > 0,
            path,
            "number",
            "Expected a positive number",
        )?;
        match &mut self.operation {
            PullOperation::Merge { head_sha, .. } => len(head_sha, 1, usize::MAX, path, "headSha"),
            PullOperation::Comment { body } => trimmed(body, 1, 60_000, path, "body"),
            PullOperation::Reply { thread_id, body } => {
                len(thread_id, 1, usize::MAX, path, "threadId")?;
                trimmed(body, 1, 60_000, path, "body")
            }
            PullOperation::Resolve { thread_id, .. } => {
                len(thread_id, 1, usize::MAX, path, "threadId")
            }
            _ => Ok(()),
        }
    }
}

impl Validate for PullLink {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.pull.validate(&join(path, "pull"))
    }
}

parsed!(Pull, PullDetail, PullAct, PullLink);
