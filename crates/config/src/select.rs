//! Picking the provider of a model.

use fl_base::{Error, Result};

use crate::schema::{HarnessConfig, ProviderConfig};

/// The shipped provider whose models are named like `model`.
pub fn infer_provider(model: &str) -> Option<&'static str> {
    let id = model.to_lowercase();
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| id.starts_with(p));
    Some(if starts(&["claude"]) {
        "anthropic"
    } else if starts(&["gpt", "o1", "o3", "o4"]) || id.contains("codex") {
        "openai"
    } else if starts(&["gemini"]) {
        "google"
    } else if starts(&["deepseek"]) {
        "deepseek"
    } else if starts(&["kimi", "moonshot"]) {
        "moonshotai"
    } else if starts(&["glm"]) {
        "zai"
    } else if starts(&["qwen"]) {
        "alibaba"
    } else if starts(&["llama", "whisper"]) {
        "groq"
    } else {
        return None;
    })
}

/// The configured provider `name`.
pub fn provider_config<'a>(config: &'a HarnessConfig, name: &str) -> Result<&'a ProviderConfig> {
    config.providers.get(name).ok_or_else(|| {
        if config.providers.is_empty() {
            return Error::invalid("No provider is connected. Add one in the settings.");
        }
        let known: Vec<&str> = config.providers.keys().map(String::as_str).collect();
        let known = known.join(", ");
        Error::invalid(format!(
            "provider \"{name}\" is not configured; known: {known}"
        ))
    })
}

/// Splits "provider/model" at the first slash that ends a configured provider's id.
pub fn parse_address<'a>(config: &HarnessConfig, address: &'a str) -> Option<(&'a str, &'a str)> {
    address
        .match_indices('/')
        .filter(|&(at, _)| at > 0)
        .map(|(at, _)| (&address[..at], &address[at + 1..]))
        .find(|(provider, _)| config.providers.contains_key(*provider))
}
