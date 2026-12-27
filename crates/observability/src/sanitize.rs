//! Names that identify nobody, and properties that are safe to send.

use fl_base::redact::redact;
use fl_base::strings::trim;
use fl_base::utf16;
use serde_json::{Map, Value};

const BUILTIN_TOOLS: [&str; 29] = [
    "read",
    "media_read",
    "write",
    "edit",
    "apply_patch",
    "notebook_edit",
    "delete",
    "move",
    "todo",
    "task",
    "grep",
    "glob",
    "ask",
    "web_fetch",
    "web_search",
    "generate_image",
    "terminal",
    "bash",
    "jobs",
    "done",
    "memory",
    "context",
    "skill",
    "module",
    "tool_search",
    "worker",
    "ask_talker",
    "criterion",
    "batch_exec",
];

const BUILTIN_PROVIDERS: [&str; 11] = [
    "openai",
    "anthropic",
    "google",
    "openrouter",
    "deepseek",
    "moonshotai",
    "zai",
    "alibaba",
    "groq",
    "cerebras",
    "ollama",
];

const MAX_STRING_LENGTH: usize = 128;

/// A built-in tool keeps its name; others become `mcp` or `module_tool`.
pub fn normalize_tool_name(name: &str) -> &str {
    if BUILTIN_TOOLS.contains(&name) {
        name
    } else if name.starts_with("mcp_") {
        "mcp"
    } else {
        "module_tool"
    }
}

/// A known provider keeps its id; others become `custom`.
pub fn normalize_provider(provider: &str) -> &str {
    if BUILTIN_PROVIDERS.contains(&provider) {
        provider
    } else {
        "custom"
    }
}

/// The model of a known provider, else `custom`.
pub fn normalize_model(provider: &str, model: &str) -> String {
    if !BUILTIN_PROVIDERS.contains(&provider) {
        return "custom".to_owned();
    }
    let safe = utf16::head(trim(&redact(model)), 96).to_owned();
    if safe.is_empty() {
        "unknown".to_owned()
    } else {
        safe
    }
}

/// Keeps booleans, numbers and redacted strings of at most 128 characters.
pub fn sanitize_properties(input: Value) -> Map<String, Value> {
    let Value::Object(input) = input else {
        return Map::new();
    };
    input
        .into_iter()
        .filter_map(|(key, value)| match value {
            Value::Bool(_) | Value::Number(_) => Some((key, value)),
            Value::String(text) => {
                let safe = utf16::head(&redact(&text), MAX_STRING_LENGTH).to_owned();
                Some((key, safe.into()))
            }
            _ => None,
        })
        .collect()
}
