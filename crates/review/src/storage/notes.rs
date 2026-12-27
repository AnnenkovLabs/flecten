//! The findings the user marked as intended, and the last scope suggestions.

use fl_base::Result;
use fl_proto_services::review_run::{ReviewSuggestStatus, ReviewSuggestions};
use serde::{Deserialize, Serialize};

use super::{Storage, read_json, write_json};
use crate::text::squash;

const DISMISSALS_FILE: &str = "dismissals.json";
const SUGGESTIONS_FILE: &str = "suggestions.json";
const KEPT_DISMISSALS: usize = 200;

/// Reviews of this project do not raise it again.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Dismissal {
    pub file: String,
    pub title: String,
    #[serde(default)]
    pub created_at: String,
    /// The code the finding quoted: its title is the model's wording and changes between runs.
    #[serde(default)]
    pub evidence: String,
}

impl Dismissal {
    fn same(&self, file: &str, title: &str) -> bool {
        self.file == file && self.title == title
    }

    /// The same quoted code, whatever the finding was called.
    pub fn quotes(&self, evidence: &str) -> bool {
        !self.evidence.is_empty() && squash(&self.evidence) == squash(evidence)
    }
}

impl Storage {
    pub async fn dismissals(&self) -> Vec<Dismissal> {
        let raw = read_json(&self.dir.join(DISMISSALS_FILE)).await;
        let Some(serde_json::Value::Array(items)) = raw else {
            return Vec::new();
        };
        items
            .into_iter()
            .filter_map(|item| fl_base::json::from_value(item).ok())
            .collect()
    }

    async fn save_dismissals(&self, entries: &[Dismissal]) -> Result<()> {
        let kept = &entries[entries.len().saturating_sub(KEPT_DISMISSALS)..];
        write_json(&self.dir.join(DISMISSALS_FILE), &kept).await
    }

    pub async fn remember(&self, entries: &[Dismissal]) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut stored = self.dismissals().await;
        let created_at = fl_base::time::now_iso();
        for entry in entries {
            if !stored
                .iter()
                .any(|item| item.same(&entry.file, &entry.title))
            {
                stored.push(Dismissal {
                    created_at: created_at.clone(),
                    ..entry.clone()
                });
            }
        }
        self.save_dismissals(&stored).await
    }

    /// Takes back decisions, so the findings can be raised again.
    pub async fn forget(&self, entries: &[Dismissal]) -> Result<()> {
        let mut stored = self.dismissals().await;
        let before = stored.len();
        stored.retain(|item| {
            !entries.iter().any(|entry| {
                item.same(&entry.file, &entry.title)
                    || (item.file == entry.file && item.quotes(&entry.evidence))
            })
        });
        if stored.len() == before {
            return Ok(());
        }
        self.save_dismissals(&stored).await
    }

    pub async fn suggestions(&self) -> Option<ReviewSuggestions> {
        let raw = read_json(&self.dir.join(SUGGESTIONS_FILE)).await?;
        let parsed = ReviewSuggestions::parse(raw).ok()?;
        (parsed.status == ReviewSuggestStatus::Ready).then_some(parsed)
    }

    pub async fn save_suggestions(&self, suggestions: &ReviewSuggestions) -> Result<()> {
        write_json(&self.dir.join(SUGGESTIONS_FILE), suggestions).await
    }
}
