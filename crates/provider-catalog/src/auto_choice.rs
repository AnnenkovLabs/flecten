//! Which of the live protocols serves a model, and what to say when nothing answered.

use fl_base::Error;
use fl_base::json::JsonObject;
use fl_config::{ModelConfig, Protocol};
use indexmap::IndexSet;
use serde_json::Value;

use crate::explicit::transport_failure;

pub(crate) struct Seen {
    pub id: String,
    pub raw: JsonObject,
    pub model: ModelConfig,
    pub sources: IndexSet<Protocol>,
}

fn family(id: &str, raw: &JsonObject, owner: &str, name: &str) -> bool {
    let lower = id.to_lowercase();
    let owned = raw.get("owned_by").and_then(Value::as_str);
    owned.is_some_and(|owned| owned.to_lowercase() == owner)
        || lower.starts_with(name)
        || lower.contains(&format!("/{name}"))
}

pub(crate) fn choose_protocol(
    seen: &Seen,
    live: &IndexSet<Protocol>,
    hint: Option<Protocol>,
) -> Protocol {
    use Protocol::{AnthropicMessages, Gemini, OpenaiChat, OpenaiResponses};
    if let (1, Some(&only)) = (seen.sources.len(), seen.sources.first()) {
        let moved =
            only == OpenaiChat && !live.contains(&OpenaiChat) && live.contains(&OpenaiResponses);
        return if moved { OpenaiResponses } else { only };
    }
    if family(&seen.id, &seen.raw, "anthropic", "claude") && live.contains(&AnthropicMessages) {
        return AnthropicMessages;
    }
    if family(&seen.id, &seen.raw, "google", "gemini") && live.contains(&Gemini) {
        return Gemini;
    }
    hint.filter(|hint| matches!(hint, OpenaiChat | OpenaiResponses) && live.contains(hint))
        .or_else(|| {
            [OpenaiChat, OpenaiResponses, AnthropicMessages, Gemini]
                .into_iter()
                .find(|protocol| live.contains(protocol))
        })
        .or_else(|| seen.sources.first().copied())
        .unwrap_or(OpenaiChat)
}

pub(crate) fn no_list(base: &str, statuses: &[u16]) -> Error {
    let refused = |status: u16, retryable| {
        let message = format!("cannot read models from {base}: HTTP {status}");
        transport_failure(message, Some(status), retryable)
    };
    if let Some(&status) = statuses.iter().find(|&&s| s == 401 || s == 403) {
        return refused(status, false);
    }
    if let Some(&status) = statuses.iter().find(|&&s| s == 429 || s >= 500) {
        return refused(status, true);
    }
    let message = format!(
        "cannot read models from {base}: none of OpenAI, Anthropic, or Gemini model endpoints responded"
    );
    let status = statuses.first().copied();
    transport_failure(message, status, status.is_none())
}
