//! Keeps the keys of the user's file that this build does not know.

use serde_json::Value;

/// Copies into `next` what `old` holds and `known`, the parsed form of `old`, does not.
pub(crate) fn keep_unknown(next: &mut Value, old: &Value, known: &Value) {
    match (next, old, known) {
        (Value::Object(next), Value::Object(old), Value::Object(known)) => {
            for (key, value) in old {
                match (next.get_mut(key), known.get(key)) {
                    (Some(next), Some(known)) => keep_unknown(next, value, known),
                    (None, None) => {
                        next.insert(key.clone(), value.clone());
                    }
                    _ => {}
                }
            }
        }
        (Value::Array(next), Value::Array(old), Value::Array(known)) => {
            // An entry that did not change takes its unknown keys along, wherever it moved.
            // shortcut: an edited entry loses them; match by identity if list entries gain keys.
            let mut used = vec![false; known.len()];
            for entry in next {
                let length = known.len().min(old.len());
                if let Some(at) = (0..length).find(|&i| !used[i] && known[i] == *entry) {
                    used[at] = true;
                    keep_unknown(entry, &old[at], &known[at]);
                }
            }
        }
        _ => {}
    }
}
