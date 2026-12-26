//! What a review looks at and how it is started.

use fl_proto::check::{count, ensure, join, len, opt_len};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use crate::review_run::{ReviewOverview, ReviewRun, ReviewRunRef, ReviewSuggestions};

str_enum!(ReviewMode { Single = "single", Panel = "panel", Swarm = "swarm" });
str_enum!(ReviewSeverity { Critical = "critical", High = "high", Medium = "medium", Low = "low" });
str_enum!(BuiltinLensId {
    Correctness = "correctness", Security = "security", Performance = "performance",
    Maintainability = "maintainability", Tests = "tests", Intent = "intent",
    Adversarial = "adversarial", Accessibility = "accessibility", Seo = "seo",
    Contracts = "contracts",
});
str_enum!(ReviewPresetKind {
    Uncommitted = "uncommitted", LastCommit = "last-commit", Unpushed = "unpushed",
    Branch = "branch", SinceRelease = "since-release",
});
str_enum!(ReviewTriage {
    Open = "open", Fixing = "fixing", Wrong = "wrong", Intended = "intended", Later = "later",
});

pub const REVIEW_MAX_LENSES: usize = 12;
pub const REVIEW_MAX_MODELS: usize = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ReviewLens {
    Builtin {
        id: BuiltinLensId,
    },
    Custom {
        id: String,
        title: String,
        instructions: String,
    },
}

/// A change (a diff) or an area (files as they stand).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ReviewTarget {
    Uncommitted,
    LastCommit,
    Unpushed,
    Branch,
    SinceRelease,
    Range {
        from: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },
    Paths {
        paths: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    Session {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// A scope the user described in words.
    Brief {
        text: String,
    },
    Project,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewModel {
    pub provider: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewStartInput {
    pub target: ReviewTarget,
    pub lenses: Vec<ReviewLens>,
    pub mode: ReviewMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<ReviewModel>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// Run ids name files on disk, so only the characters of new ids are accepted.
pub fn is_review_run_id(id: &str) -> bool {
    (4..=80).contains(&id.len())
        && id.starts_with("rv_")
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewRunRefInput {
    pub id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReviewSuggestInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ReviewModel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewTriageInput {
    pub id: String,
    pub finding_ids: Vec<String>,
    pub triage: ReviewTriage,
}

/// The `review` field of a response to any `review.*` command.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReviewReply {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overview: Option<ReviewOverview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestions: Option<ReviewSuggestions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<ReviewRun>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs: Option<Vec<ReviewRunRef>>,
    /// The prompt of the chat that fixes the findings marked as `fixing`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff: Option<String>,
}

impl Validate for ReviewLens {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        let ReviewLens::Custom {
            id,
            title,
            instructions,
        } = self
        else {
            return Ok(());
        };
        len(id, 1, 80, path, "id")?;
        len(title, 1, 80, path, "title")?;
        len(instructions, 1, 4000, path, "instructions")
    }
}

impl Validate for ReviewTarget {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            ReviewTarget::Range { from, to } => {
                len(from, 1, 200, path, "from")?;
                opt_len(to, 1, 200, path, "to")
            }
            ReviewTarget::Paths { paths, title } => {
                count(paths.len(), 1, 60, path, "paths")?;
                paths
                    .iter()
                    .try_for_each(|item| len(item, 1, 400, path, "paths"))?;
                opt_len(title, 0, 120, path, "title")
            }
            ReviewTarget::Session { session_id, title } => {
                len(session_id, 1, 200, path, "sessionId")?;
                opt_len(title, 0, 160, path, "title")
            }
            ReviewTarget::Brief { text } => len(text, 1, 2000, path, "text"),
            _ => Ok(()),
        }
    }
}

impl Validate for ReviewModel {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.provider, 1, 120, path, "provider")?;
        len(&self.model, 1, 200, path, "model")
    }
}

impl Validate for ReviewStartInput {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.target.validate(&join(path, "target"))?;
        count(self.lenses.len(), 1, REVIEW_MAX_LENSES, path, "lenses")?;
        self.lenses.validate(&join(path, "lenses"))?;
        if let Some(models) = &mut self.models {
            count(models.len(), 0, REVIEW_MAX_MODELS, path, "models")?;
            models.validate(&join(path, "models"))?;
        }
        opt_len(&self.note, 0, 4000, path, "note")?;
        opt_len(&self.language, 0, 40, path, "language")
    }
}

impl Validate for ReviewRunRefInput {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(is_review_run_id(&self.id), path, "id", "Invalid input")
    }
}

impl Validate for ReviewSuggestInput {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.model.validate(&join(path, "model"))?;
        opt_len(&self.language, 0, 40, path, "language")
    }
}

impl Validate for ReviewTriageInput {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(is_review_run_id(&self.id), path, "id", "Invalid input")?;
        count(self.finding_ids.len(), 1, 200, path, "findingIds")?;
        self.finding_ids
            .iter()
            .try_for_each(|id| len(id, 1, 40, path, "findingIds"))
    }
}

parsed!(
    ReviewLens,
    ReviewTarget,
    ReviewModel,
    ReviewStartInput,
    ReviewRunRefInput,
    ReviewSuggestInput,
    ReviewTriageInput,
);
