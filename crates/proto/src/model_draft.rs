//! Merging model edits from a settings draft over newer saved metadata.

use serde_json::{Map, Value};

/// Applies what the draft changed since `baseline` on top of `fresh`.
pub fn merge_model_draft(
    fresh: &Map<String, Value>,
    draft: &Map<String, Value>,
    baseline: &Map<String, Value>,
) -> Map<String, Value> {
    let mut merged = fresh.clone();
    let ids = draft
        .keys()
        .chain(baseline.keys().filter(|id| !draft.contains_key(*id)));
    for id in ids {
        let (edited, saved) = (draft.get(id), baseline.get(id));
        if edited == saved {
            continue;
        }
        let Some(edited) = edited else {
            merged.shift_remove(id);
            continue;
        };
        match (saved, edited, merged.get_mut(id)) {
            (Some(Value::Object(saved)), Value::Object(edited), Some(Value::Object(target))) => {
                for key in saved.keys().chain(edited.keys()) {
                    match edited.get(key) {
                        value if value == saved.get(key) => {}
                        Some(value) => {
                            target.insert(key.clone(), value.clone());
                        }
                        None => {
                            target.shift_remove(key);
                        }
                    }
                }
            }
            _ => {
                merged.insert(id.clone(), edited.clone());
            }
        }
    }
    merged
}
