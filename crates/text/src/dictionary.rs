//! Alias lookup with local overrides, wrong keyboard layout and one-typo recovery.

use std::sync::OnceLock;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::dictionary_text::*;

/// One entry to index; the caller passes a single entry per id, the local one when it has both.
#[derive(Clone, Debug)]
pub struct DictionaryEntry {
    pub id: String,
    pub is_local: bool,
    pub term: String,
    pub aliases: Vec<String>,
}

/// A matched entry, by its position in the indexed list, and the alias that named it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictionaryHit {
    pub slot: usize,
    pub matched_alias: String,
}

struct ExactMatch {
    slot: usize,
    matched_alias: String,
}

struct Candidate<'a> {
    slot: usize,
    matched_alias: &'a str,
    start: usize,
    end: usize,
    cost: u8,
}

/// Keys that allow a typo, by length, and where to find those with the same three characters at
/// one end. They have eight characters or more, so one edit leaves one of the two ends as it was.
struct TypoTable {
    keys: Vec<(Vec<char>, String)>,
    ends: FxHashMap<(End, [char; 3]), Vec<usize>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum End {
    First,
    Last,
}

fn ends(chars: &[char]) -> impl Iterator<Item = (End, [char; 3])> {
    let first = chars.first_chunk().map(|part| (End::First, *part));
    let last = chars.last_chunk().map(|part| (End::Last, *part));
    first.into_iter().chain(last)
}

impl TypoTable {
    fn new(keys: &[String]) -> Self {
        let mut keys: Vec<(Vec<char>, String)> = keys
            .iter()
            .filter(|key| allows_typo(key))
            .map(|key| (key.chars().collect(), key.clone()))
            .collect();
        keys.sort_by_key(|(chars, _)| chars.len());
        let mut table = FxHashMap::<_, Vec<usize>>::default();
        for (at, (chars, _)) in keys.iter().enumerate() {
            for end in ends(chars) {
                table.entry(end).or_default().push(at);
            }
        }
        Self { keys, ends: table }
    }

    /// The keys that differ from `chars` by one typo, the shortest first.
    fn near(&self, chars: &[char]) -> impl Iterator<Item = &str> {
        let mut near: Vec<usize> = ends(chars)
            .filter_map(|end| self.ends.get(&end))
            .flatten()
            .copied()
            .filter(|at| one_typo_chars(chars, &self.keys[*at].0))
            .collect();
        near.sort_unstable();
        near.dedup();
        near.into_iter().map(|at| self.keys[at].1.as_str())
    }
}

/// An index built once per dictionary revision and matched against every prompt.
pub struct DictionaryIndex {
    ids: Vec<String>,
    is_local: Vec<bool>,
    exact: FxHashMap<String, Vec<ExactMatch>>,
    exact_keys_order: Vec<String>,
    span_limit: usize,
    /// Characters of the longest text that can match, with a typo.
    longest: usize,
    typos: OnceLock<TypoTable>,
}

impl DictionaryIndex {
    /// Indexes every term and alias; the typo table is built on the first prompt that needs it.
    pub fn new(entries: Vec<DictionaryEntry>) -> Self {
        let mut exact: FxHashMap<String, Vec<ExactMatch>> =
            FxHashMap::with_capacity_and_hasher(entries.len() * 3, Default::default());
        let mut exact_keys_order: Vec<String> = Vec::with_capacity(entries.len() * 3);
        let mut span_limit = 1usize;
        let mut key_buf = String::with_capacity(64);
        let mut ids = Vec::with_capacity(entries.len());
        let mut is_local = Vec::with_capacity(entries.len());

        for (slot, entry) in entries.into_iter().enumerate() {
            ids.push(entry.id);
            is_local.push(entry.is_local);
            let mut add_alias = |alias: &str| {
                let count = dictionary_key_and_count(alias, &mut key_buf);
                if count == 0 {
                    return;
                }
                if count > span_limit {
                    span_limit = count;
                }
                if let Some(list) = exact.get_mut(key_buf.as_str()) {
                    list.push(ExactMatch {
                        slot,
                        matched_alias: alias.to_owned(),
                    });
                } else {
                    let key_owned = key_buf.clone();
                    exact_keys_order.push(key_owned.clone());
                    exact.insert(
                        key_owned,
                        vec![ExactMatch {
                            slot,
                            matched_alias: alias.to_owned(),
                        }],
                    );
                }
            };
            add_alias(&entry.term);
            for alias in &entry.aliases {
                add_alias(alias);
            }
        }

        let longest = exact_keys_order.iter().map(|key| key.chars().count()).max();
        Self {
            ids,
            is_local,
            exact,
            longest: longest.unwrap_or_default() + 1,
            exact_keys_order,
            span_limit,
            typos: OnceLock::new(),
        }
    }

    /// Non-overlapping entries named in `prompt`, in prompt order, one hit per entry.
    pub fn match_prompt(&self, prompt: &str) -> Vec<DictionaryHit> {
        let words: Vec<_> = dictionary_tokens(prompt)
            .iter()
            .map(|word| (word.chars().count(), keyboard_variants(word)))
            .collect();

        let mut candidates: Vec<Candidate<'_>> = Vec::new();
        let mut spans: [String; 5] = Default::default();
        let mut variant_chars: Vec<char> = Vec::with_capacity(64);
        let mut matches: Vec<(usize, &str, u8)> = Vec::new();

        for start in 0..words.len() {
            spans.iter_mut().for_each(String::clear);
            let max_end = words.len().min(start + self.span_limit);
            let mut span_chars = 0usize;
            for (end, (chars, word)) in words.iter().enumerate().take(max_end).skip(start) {
                span_chars += chars;
                if span_chars > self.longest.min(160) {
                    break;
                }
                for (span, word) in spans.iter_mut().zip(word) {
                    span.push_str(word);
                }
                let shown = if span_chars >= 5 { spans.len() } else { 1 };
                let variants = || {
                    let all = spans[..shown].iter().enumerate();
                    all.filter(|(at, variant)| !spans[..*at].contains(variant))
                };

                matches.clear();
                for (v_idx, variant) in variants() {
                    if let Some(list) = self.exact.get(variant.as_str()) {
                        let cost = if v_idx == 0 { 0u8 } else { 1u8 };
                        for item in list {
                            matches.push((item.slot, item.matched_alias.as_str(), cost));
                        }
                    }
                }

                if matches.is_empty() && allows_typo(&spans[0]) {
                    let typos = self
                        .typos
                        .get_or_init(|| TypoTable::new(&self.exact_keys_order));
                    for (v_idx, variant) in variants() {
                        variant_chars.clear();
                        variant_chars.extend(variant.chars());
                        let cost = if v_idx == 0 { 2u8 } else { 3u8 };
                        for key in typos.near(&variant_chars) {
                            for item in &self.exact[key] {
                                matches.push((item.slot, &item.matched_alias, cost));
                            }
                        }
                    }
                }

                if matches.is_empty() {
                    continue;
                }

                let best = matches.iter().fold(u8::MAX, |best, m| best.min(m.2));
                matches.retain(|m| m.2 == best);
                if best <= 1 && matches.iter().any(|m| self.is_local[m.0]) {
                    matches.retain(|m| self.is_local[m.0]);
                }

                let first_slot = matches[0].0;
                if !matches
                    .iter()
                    .all(|m| self.ids[m.0] == self.ids[first_slot])
                {
                    continue;
                }
                let (slot, matched_alias, cost) = matches[0];
                candidates.push(Candidate {
                    slot,
                    matched_alias,
                    start,
                    end,
                    cost,
                });
            }
        }

        candidates.sort_by(|a, b| {
            a.cost
                .cmp(&b.cost)
                .then_with(|| (b.end - b.start).cmp(&(a.end - a.start)))
                .then_with(|| a.start.cmp(&b.start))
                .then_with(|| self.ids[a.slot].cmp(&self.ids[b.slot]))
        });

        let mut occupied = vec![false; words.len()];
        let mut seen_slots: FxHashSet<usize> = FxHashSet::default();
        let mut found: Vec<Candidate<'_>> = Vec::new();

        for candidate in candidates {
            if occupied[candidate.start..=candidate.end].iter().any(|&v| v) {
                continue;
            }
            for slot in &mut occupied[candidate.start..=candidate.end] {
                *slot = true;
            }
            if seen_slots.insert(candidate.slot) {
                found.push(candidate);
            }
        }

        found.sort_by_key(|c| c.start);
        found
            .into_iter()
            .map(|c| DictionaryHit {
                slot: c.slot,
                matched_alias: c.matched_alias.to_owned(),
            })
            .collect()
    }
}
