//! How new knowledge joins what is already known.

use std::collections::{HashMap, HashSet};

use fl_base::hash::sha256_hex;
use fl_base::{Error, Result, codes, time, utf16};
use fl_proto_services::twin::{
    TwinCandidate, TwinEntry, TwinEvidence, TwinKind, TwinLayer, TwinReaction, TwinSourceId,
    TwinTeach,
};

use crate::library::TwinLibraryContent;
use crate::state::TwinState;

/// What was learned from one import or one remark.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TwinAdditions {
    pub candidates: Vec<TwinCandidate>,
    pub digests: Vec<String>,
    /// Generalizations that words disprove, each with when those words were said. Newer words
    /// only: the cases under them stay.
    pub retired: Vec<(String, i64)>,
}

/// When the newest words under an entry were said. An old case without that moment was said
/// before it was saved.
pub fn words_of_entry_at(entry: &TwinEntry) -> i64 {
    let said = entry
        .candidate
        .evidence
        .iter()
        .filter_map(|item| item.said_at);
    said.max()
        .or_else(|| time::parse_iso(&entry.updated_at))
        .unwrap_or_default()
}

/// The state after learning, and what entered the library.
#[derive(Debug, Clone, PartialEq)]
pub struct TwinMerged {
    pub entries: Vec<TwinEntry>,
    pub candidates: Vec<TwinCandidate>,
    pub processed: Vec<String>,
    pub accepted: Vec<TwinCandidate>,
}

// shortcut: 50,000 message hashes; add a source cursor if long-running imports exceed this bound.
fn with_processed(current: &[String], added: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut all: Vec<String> = current
        .iter()
        .chain(added)
        .filter(|digest| seen.insert(digest.as_str()))
        .cloned()
        .collect();
    all.drain(..all.len().saturating_sub(50_000));
    all
}

/// Adds what was learned. When the library is full, the oldest bare summaries leave first and
/// what still does not fit waits for review.
pub fn merge_twin_additions(
    state: &TwinState,
    learned: &TwinAdditions,
    max_entries: usize,
    strict_room: bool,
) -> Result<TwinMerged> {
    let is_retired = |entry: &TwinEntry| {
        let id = &entry.candidate.id;
        let mut against = learned.retired.iter().filter(|(retired, _)| retired == id);
        against.any(|(_, said_at)| *said_at >= words_of_entry_at(entry))
    };
    let mut current: Vec<TwinEntry> = state
        .entries
        .iter()
        .filter(|entry| {
            matches!(entry.candidate.layer, TwinLayer::Case | TwinLayer::Rule) || !is_retired(entry)
        })
        .cloned()
        .collect();
    let mut known: HashSet<String> = current.iter().map(|e| e.candidate.id.clone()).collect();
    let mut additions: Vec<TwinCandidate> = learned
        .candidates
        .iter()
        .filter(|c| known.insert(c.id.clone()))
        .cloned()
        .collect();
    let overflow = (current.len() + additions.len()).saturating_sub(max_entries);
    if overflow > 0 {
        let mut hints: Vec<&TwinEntry> = current
            .iter()
            .filter(|entry| entry.candidate.layer == TwinLayer::Hint)
            .collect();
        hints.sort_by(|a, b| a.updated_at.cmp(&b.updated_at));
        let leaving: HashSet<String> = hints
            .into_iter()
            .take(overflow)
            .map(|entry| entry.candidate.id.clone())
            .collect();
        current.retain(|entry| !leaving.contains(&entry.candidate.id));
    }
    let room = max_entries.saturating_sub(current.len());
    if strict_room && room == 0 && !additions.is_empty() {
        return Err(Error::new(
            codes::TOO_LARGE,
            "Twin profile is full. Remove obsolete traits before learning more.",
        ));
    }
    let waiting = additions.split_off(room.min(additions.len()));
    let mut listed: HashSet<String> = current
        .iter()
        .map(|entry| entry.candidate.id.clone())
        .chain(additions.iter().map(|c| c.id.clone()))
        .chain(state.candidates.iter().map(|c| c.id.clone()))
        .collect();
    let mut candidates = state.candidates.clone();
    candidates.extend(waiting.into_iter().filter(|c| listed.insert(c.id.clone())));
    let dropped = candidates.split_off(candidates.len().min(100));
    let now = time::now_iso();
    current.extend(additions.iter().map(|candidate| TwinEntry {
        candidate: candidate.clone(),
        revision: 1,
        updated_at: now.clone(),
    }));
    // What found no place is not learned: its words are read again by the next import.
    let lost: HashSet<&str> = dropped
        .iter()
        .flat_map(|candidate| &candidate.evidence)
        .map(|item| item.digest.as_str())
        .collect();
    let mut digests = learned.digests.clone();
    digests.retain(|digest| !lost.contains(digest.as_str()));
    let processed = if digests.is_empty() {
        state.processed.clone()
    } else {
        with_processed(&state.processed, &digests)
    };
    Ok(TwinMerged {
        entries: current,
        candidates,
        processed,
        accepted: additions,
    })
}

/// Applies only what this save changed, so entries learned by another project survive.
pub(crate) fn merge_saved(
    current: TwinLibraryContent,
    previous: &TwinState,
    next: &TwinState,
) -> Result<TwinLibraryContent> {
    let before: HashMap<&str, &TwinEntry> = previous
        .entries
        .iter()
        .map(|entry| (entry.candidate.id.as_str(), entry))
        .collect();
    let kept: HashSet<&str> = next
        .entries
        .iter()
        .map(|entry| entry.candidate.id.as_str())
        .collect();
    let mut changed: HashMap<&str, &TwinEntry> = next
        .entries
        .iter()
        .filter(|entry| before.get(entry.candidate.id.as_str()) != Some(entry))
        .map(|entry| (entry.candidate.id.as_str(), entry))
        .collect();
    let mut entries = Vec::with_capacity(current.entries.len());
    for entry in current.entries {
        let id = entry.candidate.id.as_str();
        let existed = before.contains_key(id);
        if existed && !kept.contains(id) {
            continue;
        }
        match changed.remove(id) {
            Some(edited) if existed => {
                if edited.revision <= entry.revision {
                    return Err(Error::invalid(
                        "Twin revision conflict. Reload before editing this trait.",
                    ));
                }
                entries.push(edited.clone());
            }
            _ => entries.push(entry),
        }
    }
    entries.extend(
        next.entries
            .iter()
            .filter(|entry| {
                let id = entry.candidate.id.as_str();
                !before.contains_key(id) && changed.remove(id).is_some()
            })
            .cloned(),
    );
    Ok(TwinLibraryContent {
        entries,
        processed: with_processed(&current.processed, &next.processed),
    })
}

/// The user wrote this one by hand, so it is a rule, with their own edit as the example.
pub fn build_taught_twin_candidate(taught: &TwinTeach) -> TwinCandidate {
    let digest = |text: &str| sha256_hex(text.as_bytes());
    // A value of strings and small numbers always serializes.
    let written = serde_json::to_string(taught).unwrap_or_default();
    let quote = taught.content.clone();
    TwinCandidate {
        id: digest(&written)[..40].to_owned(),
        kind: TwinKind::Lesson,
        layer: TwinLayer::Rule,
        area: None,
        reaction: taught.reaction.unwrap_or(TwinReaction::Calm),
        strength: taught.strength.unwrap_or(2),
        voice: taught
            .voice
            .clone()
            .unwrap_or_else(|| utf16::head(&taught.content, 600).to_owned()),
        summary: taught.summary.clone(),
        content: taught.content.clone(),
        applies_when: taught.applies_when.clone(),
        before: taught.before.clone().unwrap_or_default(),
        after: taught.after.clone().unwrap_or_default(),
        basis: Vec::new(),
        evidence: vec![TwinEvidence {
            source_id: TwinSourceId::Flecten,
            session_id: "twin-editor".to_owned(),
            reference: taught
                .path
                .clone()
                .unwrap_or_else(|| "Twin profile editor".to_owned()),
            digest: digest(&quote),
            quote,
            preceding_assistant: None,
            said_at: Some(time::now_ms()),
        }],
    }
}
