//! What reasoning a model offers.

use fl_proto::reasoning_effort::ReasoningEffort;

use crate::schema::{ModelConfig, ReasoningMode};

const DEFAULT_LEVELS: [ReasoningEffort; 3] = [
    ReasoningEffort::Low,
    ReasoningEffort::Medium,
    ReasoningEffort::High,
];

/// The effort levels to choose from; empty for a model that does not reason.
pub fn reasoning_levels(model: Option<&ModelConfig>) -> Vec<ReasoningEffort> {
    if model.and_then(|model| model.reasoning) == Some(false) {
        return Vec::new();
    }
    model
        .and_then(|model| model.reasoning_levels.as_ref())
        .filter(|levels| !levels.is_empty())
        .map_or_else(|| DEFAULT_LEVELS.to_vec(), Clone::clone)
}

/// How the model takes its reasoning setting.
pub fn reasoning_mode(model: Option<&ModelConfig>) -> ReasoningMode {
    model
        .and_then(|model| model.reasoning_mode)
        .unwrap_or(ReasoningMode::Effort)
}
