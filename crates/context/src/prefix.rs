//! The identity of the cached start of a prompt.

use fl_base::hash::Fnv1a;
use fl_base::{Code, Error, Result};

const PREFIX_CHANGED: Code = Code::new("prefix_changed");

/// FNV-1a over the system text, a zero and the page summary, as 16 hexadecimal digits.
pub fn prefix_hash(system: &str, page_summary: &str) -> String {
    let mut hash = Fnv1a::new();
    hash.text(system);
    hash.unit(0);
    hash.text(page_summary);
    hash.hex()
}

/// Fails when the cached start of the prompt is no longer the one of `expected_hash`.
pub fn assert_stable_prefix(expected_hash: &str, system: &str, page_summary: &str) -> Result<()> {
    let current = prefix_hash(system, page_summary);
    if current == expected_hash {
        return Ok(());
    }
    Err(Error::new(
        PREFIX_CHANGED,
        format!("stable prefix changed: expected {expected_hash}, got {current}"),
    ))
}
