//! Bounds and cross-field rules that the shape alone does not express.

mod cross;
mod provider;
mod sections;

use fl_proto::Issue;

pub(crate) use provider::provider;
pub use provider::validate_model;
pub use sections::is_language_tag;
pub(crate) use sections::mcp_server;

use crate::schema::HarnessConfig;

pub(crate) type Check = Result<(), Issue>;

/// Every section's first problem; also trims what the file may pad.
pub(crate) fn validate(config: &mut HarnessConfig) -> Vec<Issue> {
    let mut issues = Vec::new();
    sections::sections(config, &mut issues);
    for (id, provider) in &mut config.providers {
        issues.extend(provider::provider(provider, &format!("providers.{id}")).err());
    }
    cross::rules(config, &mut issues);
    issues
}

/// An optional whole number within inclusive bounds.
pub(crate) fn int(
    value: impl Into<Option<u64>>,
    min: u64,
    max: u64,
    path: &str,
    key: &str,
) -> Check {
    let fail = |text: String| Err(Issue::at(path, key, text));
    match value.into() {
        Some(value) if value < min => fail(format!("Too small: expected number to be >={min}")),
        Some(value) if value > max => fail(format!("Too big: expected number to be <={max}")),
        _ => Ok(()),
    }
}
