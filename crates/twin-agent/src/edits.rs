//! What the user changes by hand.

use std::collections::HashMap;
use std::sync::Arc;

use fl_base::{Abort, Error, Result, codes, time};
use fl_proto::Validate;
use fl_proto_services::twin::{
    TwinCandidate, TwinConfigure, TwinEdits, TwinEntry, TwinForget, TwinReview, TwinReviewVerdict,
    TwinSnapshot, TwinSourceId, TwinTeach, TwinUpdate,
};
use fl_twin_data::{TwinState, build_taught_twin_candidate};
use serde_json::Value;

use crate::evidence::earned_layer;
use crate::state::{Project, append_entry};

/// Every source once, in the order given.
pub(crate) fn distinct(ids: &[TwinSourceId]) -> Vec<TwinSourceId> {
    let mut kept = Vec::new();
    for id in ids {
        if !kept.contains(id) {
            kept.push(*id);
        }
    }
    kept
}

fn conflict(what: &str) -> Error {
    Error::invalid(format!(
        "Twin revision conflict. Reload before {what} this trait."
    ))
}

fn entry<'a>(state: &'a mut TwinState, id: &str) -> Option<&'a mut TwinEntry> {
    state
        .entries
        .iter_mut()
        .find(|entry| entry.candidate.id == id)
}

/// Removes an entry and its place under patterns. A pattern that is no longer seen in two
/// sessions is one case again.
fn forget_entry(entries: &mut Vec<TwinEntry>, id: &str) {
    entries.retain(|entry| entry.candidate.id != id);
    let left: HashMap<String, TwinCandidate> = entries
        .iter()
        .map(|entry| (entry.candidate.id.clone(), entry.candidate.clone()))
        .collect();
    let left: HashMap<&str, &TwinCandidate> = left.iter().map(|(id, c)| (id.as_str(), c)).collect();
    for entry in entries {
        if !entry.candidate.basis.iter().any(|basis| basis == id) {
            continue;
        }
        let case = &mut entry.candidate;
        (case.layer, case.basis) = earned_layer(case.layer, &case.basis, &case.evidence, &left);
        entry.revision += 1;
        entry.updated_at = time::now_iso();
    }
}

impl Project {
    /// Applies an edit of the user, which nothing takes back once it is asked for.
    async fn edit(
        self: Arc<Self>,
        edit: impl FnOnce(&mut TwinState) -> Result<()> + Send + 'static,
    ) -> Result<TwinSnapshot> {
        self.change(&Abort::new(), edit).await?;
        Ok(self.snapshot())
    }

    pub async fn update(self: Arc<Self>, input: Value) -> Result<TwinSnapshot> {
        let update = TwinUpdate::parse(input)?;
        self.writable()?;
        let written = serde_json::to_value(&update)?;
        let project = self.clone();
        self.edit(move |state| {
            let entry = entry(state, &update.id)
                .filter(|entry| entry.revision == update.expected_revision)
                .ok_or_else(|| conflict("editing"))?;
            project.check_clean(&written, "Remove credentials before saving a trait.")?;
            let TwinEdits {
                summary,
                content,
                applies_when,
                reaction,
                strength,
                voice,
            } = update.edits;
            entry.candidate = TwinCandidate {
                summary,
                content,
                applies_when,
                reaction,
                strength,
                voice,
                ..entry.candidate.clone()
            };
            entry.revision += 1;
            entry.updated_at = time::now_iso();
            Ok(())
        })
        .await
    }

    pub async fn configure(self: Arc<Self>, input: Value) -> Result<TwinSnapshot> {
        let settings = TwinConfigure::parse(input)?;
        if let Some(Some(model)) = &settings.training_model {
            (self.options.validate_choice)(model)?;
        }
        let is_off = settings.enabled == Some(false);
        if is_off {
            self.stop_import("Twin disabled by the user.").await;
        }
        let project = self.clone();
        let saved = self.edit(move |state| {
            state.enabled = settings.enabled.unwrap_or(state.enabled);
            if let Some(ids) = settings.source_ids {
                state.source_ids = distinct(&ids);
            }
            if let Some(model) = settings.training_model {
                state.training_model = model;
            }
            Ok(())
        });
        let saved = saved.await?;
        if is_off {
            project.switch_off();
        }
        Ok(saved)
    }

    pub async fn review(self: Arc<Self>, input: Value) -> Result<TwinSnapshot> {
        let review = TwinReview::parse(input)?;
        let project = self.clone();
        self.edit(move |state| {
            let mut candidates = state.candidates.iter();
            let index = candidates.position(|item| item.id == review.candidate_id);
            let index = index.ok_or_else(|| {
                Error::new(
                    codes::NOT_FOUND,
                    "Candidate no longer exists. Reload Twin before reviewing it.",
                )
            })?;
            let mut candidate = state.candidates.remove(index);
            if review.action == TwinReviewVerdict::Reject {
                return Ok(());
            }
            if let Some(edits) = review.edits {
                candidate = TwinCandidate {
                    summary: edits.summary,
                    content: edits.content,
                    applies_when: edits.applies_when,
                    reaction: edits.reaction.unwrap_or(candidate.reaction),
                    strength: edits.strength.unwrap_or(candidate.strength),
                    voice: edits.voice.unwrap_or(candidate.voice),
                    ..candidate
                };
            }
            candidate.validate("")?;
            let written = serde_json::to_value(&candidate)?;
            project.check_clean(&written, "Remove credentials before saving a preference.")?;
            append_entry(&mut state.entries, candidate)
        })
        .await
    }

    pub async fn forget(self: Arc<Self>, input: Value) -> Result<TwinSnapshot> {
        let forget = TwinForget::parse(input)?;
        self.edit(move |state| {
            let entry = entry(state, &forget.id)
                .ok_or_else(|| Error::new(codes::NOT_FOUND, "Twin trait not found"))?;
            if entry.revision != forget.expected_revision {
                return Err(conflict("forgetting"));
            }
            forget_entry(&mut state.entries, &forget.id);
            Ok(())
        })
        .await
    }

    pub async fn teach(self: Arc<Self>, input: Value) -> Result<TwinSnapshot> {
        let taught = TwinTeach::parse(input)?;
        let written = serde_json::to_value(&taught)?;
        self.check_clean(&written, "Remove credentials before teaching Twin.")?;
        let candidate = build_taught_twin_candidate(&taught);
        self.edit(move |state| append_entry(&mut state.entries, candidate))
            .await
    }
}
