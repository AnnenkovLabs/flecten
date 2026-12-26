//! Format checks of ids and hashes at the boundary.

use fl_proto::Issue;
use fl_proto::check::ensure;

fn is_hex(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `<prefix>` followed by 16 lowercase hex digits.
pub(crate) fn hex_id(text: &str, prefix: &str, path: &str, key: &str) -> Result<(), Issue> {
    let ok = text
        .strip_prefix(prefix)
        .is_some_and(|rest| rest.len() == 16 && is_hex(rest));
    ensure(ok, path, key, "Invalid id")
}

/// A full git object name, SHA-1 or SHA-256.
pub(crate) fn commit(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    ensure(
        matches!(text.len(), 40 | 64) && is_hex(text),
        path,
        key,
        "Invalid commit",
    )
}
