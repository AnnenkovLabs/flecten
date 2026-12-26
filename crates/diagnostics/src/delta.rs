//! Which messages of a check are new.

use std::collections::HashMap;

use fl_ports::DiagnosticItem;

fn key(item: &DiagnosticItem) -> (&str, &str) {
    (
        item.code.as_deref().unwrap_or_default(),
        item.message.trim(),
    )
}

/// The messages whose count grew with the change; lines that only moved are not new.
pub fn compute_diagnostic_delta(
    before: &[DiagnosticItem],
    after: &[DiagnosticItem],
) -> Vec<DiagnosticItem> {
    let mut counts: HashMap<(&str, &str), usize> = HashMap::new();
    for item in before {
        *counts.entry(key(item)).or_default() += 1;
    }
    after
        .iter()
        .filter(|item| match counts.get_mut(&key(item)) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        })
        .cloned()
        .collect()
}
