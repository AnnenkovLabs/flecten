//! The four protocols that models speak: OpenAI chat completions, OpenAI Responses, Anthropic
//! Messages and Gemini. Each adapter builds the request for one protocol and reads its answer.
//!
//! Prompt caches depend on the bytes of a request, so the order of its fields is part of the
//! contract: a request repeats the bytes of the one before it as far as their content is the same.

mod adapter;
mod anthropic;
mod chat;
mod compat;
mod effort_cache;
mod fields;
mod forced_tools;
mod gemini;
mod input_media;
mod model_family;
mod responses;
mod schema;
mod thinking;
mod tool_order;

pub use anthropic::create_anthropic;
pub use chat::create_openai_chat;
pub use effort_cache::{EffortEndpoint, keeps_cache_on_effort_change};
pub use gemini::create_gemini;
pub use responses::create_openai_responses;
pub use schema::{Warn, default_warn};
