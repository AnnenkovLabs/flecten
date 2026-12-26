//! Which entries a prompt names; a local entry replaces the public one with its id.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use fl_proto::dictionary::{DictionaryRecord, DictionarySource};
use fl_text::{DictionaryEntry, DictionaryHit, DictionaryIndex};

/// An entry and the alias that named it.
#[derive(Debug, Clone, PartialEq)]
pub struct DictionaryMatch {
    pub entry: DictionaryRecord,
    pub matched_alias: String,
}

fn is_local(entry: &DictionaryRecord) -> bool {
    entry.source == Some(DictionarySource::Local)
}

/// One entry per id, in the order the ids first appear.
pub(super) fn effective_entries(entries: &[DictionaryRecord]) -> Vec<&DictionaryRecord> {
    let mut slots: HashMap<&str, usize> = HashMap::new();
    let mut effective: Vec<&DictionaryRecord> = Vec::new();
    for entry in entries {
        match slots.get(entry.id.as_str()) {
            Some(&slot) if is_local(entry) => effective[slot] = entry,
            Some(_) => {}
            None => {
                slots.insert(&entry.id, effective.len());
                effective.push(entry);
            }
        }
    }
    effective
}

/// The index of the last dictionary and the hits of its last prompt. Every model request of a run
/// asks about the same prompt, and a long one takes a while to search.
struct Cached {
    signature: String,
    index: Arc<DictionaryIndex>,
    last: Option<(String, Vec<DictionaryHit>)>,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

fn hits(prompt: &str, entries: &[&DictionaryRecord]) -> Vec<DictionaryHit> {
    let mut signature = String::new();
    for entry in entries {
        for text in [&entry.id, &entry.term].into_iter().chain(&entry.aliases) {
            signature.push_str(text);
            signature.push('\u{2}');
        }
        signature.push(if is_local(entry) { '\u{3}' } else { '\u{4}' });
    }
    let lock = || CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let known = match lock().as_ref() {
        Some(cached) if cached.signature == signature => {
            if let Some((_, hits)) = cached.last.as_ref().filter(|(last, _)| last == prompt) {
                return hits.clone();
            }
            Some(cached.index.clone())
        }
        _ => None,
    };
    let index = known.unwrap_or_else(|| {
        let indexed = |entry: &&DictionaryRecord| DictionaryEntry {
            id: entry.id.clone(),
            is_local: is_local(entry),
            term: entry.term.clone(),
            aliases: entry.aliases.clone(),
        };
        Arc::new(DictionaryIndex::new(entries.iter().map(indexed).collect()))
    });
    let hits = index.match_prompt(prompt);
    *lock() = Some(Cached {
        signature,
        index,
        last: Some((prompt.to_owned(), hits.clone())),
    });
    hits
}

/// Declared aliases, word boundaries, local overrides and unambiguous one-typo recovery, in the
/// order of the prompt.
pub fn match_dictionary(prompt: &str, entries: &[DictionaryRecord]) -> Vec<DictionaryMatch> {
    let effective = effective_entries(entries);
    if effective.is_empty() {
        return Vec::new();
    }
    hits(prompt, &effective)
        .into_iter()
        .filter_map(|hit| {
            effective.get(hit.slot).map(|entry| DictionaryMatch {
                entry: (*entry).clone(),
                matched_alias: hit.matched_alias,
            })
        })
        .collect()
}
