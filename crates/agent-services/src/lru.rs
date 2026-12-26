//! Maps that forget the longest unused entry.

use std::hash::Hash;

use indexmap::{IndexMap, IndexSet};

/// Puts the entry last and drops the oldest ones over `limit`.
pub(crate) fn put<K: Hash + Eq, V>(map: &mut IndexMap<K, V>, key: K, value: V, limit: usize) {
    map.shift_remove(&key);
    map.insert(key, value);
    while map.len() > limit {
        map.shift_remove_index(0);
    }
}

/// Puts the key last and gives back what fell out over `limit`.
pub(crate) fn touch<K: Hash + Eq>(set: &mut IndexSet<K>, key: K, limit: usize) -> Vec<K> {
    set.shift_remove(&key);
    set.insert(key);
    let mut out = Vec::new();
    while set.len() > limit {
        out.extend(set.shift_remove_index(0));
    }
    out
}
