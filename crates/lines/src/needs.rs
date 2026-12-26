//! The error for a call that lacks fields.

use fl_base::{Error, Result};

/// `a`, `a and b`, or `a, b, and c`.
fn listed(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

/// Names every missing field at once: `push needs project and sandboxId.` Of a list of fields one is
/// enough. `given` tells whether a field is there and not empty.
pub fn require_fields(
    operation: &str,
    given: &dyn Fn(&str) -> bool,
    fields: &[&[&str]],
) -> Result<()> {
    let missing: Vec<_> = fields
        .iter()
        .filter(|names| !names.iter().any(|name| given(name)))
        .map(|names| names.join(" or "))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(Error::invalid(format!(
        "{operation} needs {}.",
        listed(&missing)
    )))
}

/// The same for the tools of a line, which list the fields with commas alone.
pub(crate) fn need_all(
    operation: &str,
    fields: &[&str],
    given: &dyn Fn(&str) -> bool,
) -> Result<()> {
    let missing: Vec<_> = fields.iter().copied().filter(|name| !given(name)).collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(Error::invalid(format!(
        "{operation} needs {}.",
        missing.join(", ")
    )))
}

/// One field that has to be there and not empty.
pub(crate) fn need(operation: &str, field: &str, value: Option<String>) -> Result<String> {
    let value = value.filter(|text| !text.is_empty());
    value.ok_or_else(|| Error::invalid(format!("{operation} needs {field}.")))
}
