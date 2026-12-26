//! Thinking levels written into model ids.

use std::collections::HashSet;

use indexmap::IndexMap;

use crate::reasoning_effort::ReasoningEffort;

const SEPARATORS: [char; 6] = ['-', '_', ' ', ':', '(', ')'];
/// Segments that may follow the level: claude-opus-5-5-high-thinking.
const TRAILING: [&str; 2] = ["thinking", "fast"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffortId {
    pub base: String,
    pub effort: ReasoningEffort,
}

/// Reads a level written into a model id. A name that merely ends so (qwen-max) reads the same;
/// only `effort_families` decides whether it really is one.
pub fn split_effort(id: &str) -> Option<EffortId> {
    let mut segments: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    for (at, separator) in id.match_indices(SEPARATORS).chain([(id.len(), "")]) {
        if at > start {
            segments.push((start, at));
        }
        start = at + separator.len();
    }
    let word = |index: usize| {
        segments
            .get(index)
            .map_or_else(String::new, |&(from, to)| id[from..to].to_lowercase())
    };
    let mut index = segments.len().checked_sub(1)?;
    if TRAILING.contains(&word(index).as_str()) {
        index = index.checked_sub(1)?;
    }
    let effort = ReasoningEffort::from_name(&word(index))?;
    let (from, to) = segments[index];
    let (_, previous_end) = segments[index.checked_sub(1)?];
    let bracketed = id[previous_end..from].contains('(');
    let skip = usize::from(bracketed && id[to..].starts_with(')'));
    Some(EffortId {
        base: format!("{}{}", &id[..previous_end], &id[to + skip..]),
        effort,
    })
}

/// Which of one provider's ids are levels of one model, as member id to base id. A base needs two
/// levels, or to be listed itself, or to be in the catalog; a lone member that the catalog knows by
/// its full id is a model of its own (gpt-5.1-codex-max).
pub fn effort_families(
    ids: &[String],
    in_catalog: &dyn Fn(&str) -> bool,
) -> IndexMap<String, String> {
    let listed: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut bases: IndexMap<String, Vec<&String>> = IndexMap::new();
    for id in ids {
        if let Some(split) = split_effort(id) {
            bases.entry(split.base).or_default().push(id);
        }
    }
    let mut families = IndexMap::new();
    for (base, members) in bases {
        if let [only] = members[..]
            && (!(listed.contains(base.as_str()) || in_catalog(&base)) || in_catalog(only))
        {
            continue;
        }
        for id in members {
            families.insert(id.clone(), base.clone());
        }
    }
    families
}
