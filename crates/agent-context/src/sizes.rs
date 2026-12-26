//! How large a request is and how large it may be, in tokens.

use fl_context::{PROFILE_4, estimate_messages, estimate_tokens};
use fl_events::Message;
use fl_events::provider::ToolSchema;
use fl_ports::ToolRegistry;

pub use fl_context::effective_working_set_limit;

const DEEP_KEEP_MIN: u64 = 256;

/// Tokens of recent history that a cut inside a long page keeps word for word.
pub fn deep_keep_tokens(limit: u64, estimate: u64) -> u64 {
    (limit.min(estimate) / 4).max(DEEP_KEEP_MIN)
}

/// Estimated size of the next request: system prompt, tool schemas and history.
pub fn context_estimate(system: &str, messages: &[Message], tools: &dyn ToolRegistry) -> u64 {
    request_tokens(system, messages, schema_tokens(&tools.specs()))
}

pub(crate) fn schema_tokens(specs: &[ToolSchema]) -> u64 {
    let text = serde_json::to_string(specs).unwrap_or_default();
    text_tokens(&text)
}

pub(crate) fn text_tokens(text: &str) -> u64 {
    estimate_tokens(text, PROFILE_4).tokens
}

pub(crate) fn message_tokens(messages: &[Message]) -> u64 {
    estimate_messages(messages, PROFILE_4).tokens
}

pub(crate) fn request_tokens(system: &str, messages: &[Message], tool_tokens: u64) -> u64 {
    message_tokens(messages) + text_tokens(system) + tool_tokens
}
