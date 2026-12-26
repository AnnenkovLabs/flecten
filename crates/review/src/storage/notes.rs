//! The findings the user marked as intended, and the last scope suggestions.

use fl_base::Result;
use fl_proto_services::review_run::{ReviewSuggestStatus, ReviewSuggestions};
use serde::{Deserialize, Serialize};

use super::{Storage, read_json, write_json};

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
}

impl Dismissal {
    fn same(&self, file: &str, title: &str) -> bool {
        self.file == file && self.title == title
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

    /// `entries` are pairs of file and title.
    pub async fn remember(&self, entries: &[(String, String)]) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut stored = self.dismissals().await;
        let created_at = fl_base::time::now_iso();
        for (file, title) in entries {
            if !stored.iter().any(|item| item.same(file, title)) {
                let created_at = created_at.clone();
                stored.push(Dismissal {
                    file: file.clone(),
                    title: title.clone(),
                    created_at,
                });
            }
        }
        self.save_dismissals(&stored).await
    }

    /// Takes back decisions, so the findings can be raised again.
    pub async fn forget(&self, entries: &[(String, String)]) -> Result<()> {
        let mut stored = self.dismissals().await;
        let before = stored.len();
        stored.retain(|item| !entries.iter().any(|(file, title)| item.same(file, title)));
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
