//! A plan submitted for review and the answers to it.

use serde::{Deserialize, Serialize};

use crate::check::{count, join, len, opt_len, trimmed};
use crate::{Issue, Validate, parsed, str_enum};

/// The two answers to a submitted plan, as the question gate carries them.
pub const PLAN_START: &str = "Start work";
pub const PLAN_CHANGE: &str = "Change the plan";

/// Payload of `plan.changed`. `approved` is the file of the plan being carried out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanEvent {
    pub session_id: String,
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanComment {
    /// The selected words, or empty for a comment on a whole section.
    pub quote: String,
    pub section: String,
    pub comment: String,
}

str_enum!(PlanStart { Here = "here", Clean = "clean", Chat = "chat" });

/// What the review adds to the answer of a plan question.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PlanAnswer {
    /// Absent: the user asks for changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<PlanStart>,
    /// The chat that took the work over, when `start` is `chat`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The plan as the user edited it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comments: Option<Vec<PlanComment>>,
}

/// A plan as it was shown for review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanDocument {
    pub title: String,
    pub text: String,
    /// Project-relative file of the plan.
    pub path: String,
    /// Lines of `text` that differ from the version the user commented on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<Vec<u64>>,
}

str_enum!(PlanDataKind { Plan = "plan" });
str_enum!(PlanStatus { Approved = "approved", Changes = "changes", Dismissed = "dismissed", Moved = "moved" });

/// `data` of a `plan_submit` result. Old results carry only the status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanData {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<Vec<u64>>,
    pub kind: PlanDataKind,
    pub status: PlanStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comments: Option<Vec<PlanComment>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<String>,
}

impl Validate for PlanComment {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.quote, 0, 2_000, path, "quote")?;
        len(&self.section, 0, 300, path, "section")?;
        trimmed(&mut self.comment, 1, 4_000, path, "comment")
    }
}

impl Validate for PlanAnswer {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.chat_id, 0, 128, path, "chatId")?;
        opt_len(&self.note, 0, 100_000, path, "note")?;
        opt_len(&self.text, 0, 100_000, path, "text")?;
        if let Some(comments) = &self.comments {
            count(comments.len(), 0, 100, path, "comments")?;
        }
        self.comments.validate(&join(path, "comments"))
    }
}

impl Validate for PlanData {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let lines = self.changed.iter().flatten().all(|&line| line > 0);
        crate::check::ensure(lines, path, "changed", "Expected a positive number")?;
        self.comments.validate(&join(path, "comments"))
    }
}

parsed!(PlanComment, PlanAnswer, PlanData);
