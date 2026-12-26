//! Which protocol and address a catalog entry means.

use fl_base::strings::trim_trailing_slashes;
use fl_config::{Protocol, ProtocolBaseUrls};

/// The address of a provider the catalog lists without one.
fn default_base_url(id: &str) -> Option<&'static str> {
    Some(match id {
        "openai" => "https://api.openai.com/v1",
        "anthropic" => "https://api.anthropic.com",
        "google" => "https://generativelanguage.googleapis.com/v1beta",
        "openrouter" => "https://openrouter.ai/api/v1",
        "deepseek" => "https://api.deepseek.com",
        "moonshotai" => "https://api.moonshot.ai/v1",
        "zai" => "https://api.z.ai/api/paas/v4",
        "alibaba" => "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
        "groq" => "https://api.groq.com/openai/v1",
        "cerebras" => "https://api.cerebras.ai/v1",
        _ => return None,
    })
}

pub(crate) fn protocol_for(id: &str, npm: Option<&str>, api: Option<&str>) -> Protocol {
    let text = format!(
        "{id} {} {}",
        npm.unwrap_or_default(),
        api.unwrap_or_default()
    )
    .to_lowercase();
    if id == "google" || text.contains("@ai-sdk/google") || text.contains("generativelanguage") {
        Protocol::Gemini
    } else if text.contains("@ai-sdk/anthropic") || text.contains("anthropic.com") {
        Protocol::AnthropicMessages
    } else if id == "openai" || (text.contains("@ai-sdk/openai") && !text.contains("compatible")) {
        Protocol::OpenaiResponses
    } else {
        Protocol::OpenaiChat
    }
}

/// None for an address with placeholders, which cannot be called as written.
pub(crate) fn base_url_for(id: &str, api: Option<&str>) -> Option<String> {
    match api.filter(|api| !api.is_empty()) {
        Some(api) if api.contains('$') || api.contains('<') => None,
        Some(api) => Some(trim_trailing_slashes(api).to_owned()),
        None => default_base_url(id).map(str::to_owned),
    }
}

pub(crate) fn supported_sdk(npm: Option<&str>) -> bool {
    let value = npm.unwrap_or_default().to_lowercase();
    !["cohere", "bedrock", "vertex"]
        .iter()
        .any(|name| value.contains(name))
}

/// Catalog metadata cannot expand the set of origins authorized to receive a key.
pub(crate) fn same_origin(base: &str, candidate: &str) -> bool {
    let (Ok(source), Ok(target)) = (url::Url::parse(base), url::Url::parse(candidate)) else {
        return false;
    };
    target.origin().is_tuple()
        && target.origin() == source.origin()
        && target.username().is_empty()
        && target.password().is_none()
}

pub(crate) fn url_of(urls: &ProtocolBaseUrls, protocol: Protocol) -> Option<&str> {
    match protocol {
        Protocol::OpenaiChat => urls.openai_chat.as_deref(),
        Protocol::OpenaiResponses => urls.openai_responses.as_deref(),
        Protocol::AnthropicMessages => urls.anthropic_messages.as_deref(),
        Protocol::Gemini => urls.gemini.as_deref(),
    }
}

pub(crate) fn set_url(urls: &mut ProtocolBaseUrls, protocol: Protocol, url: String) {
    let slot = match protocol {
        Protocol::OpenaiChat => &mut urls.openai_chat,
        Protocol::OpenaiResponses => &mut urls.openai_responses,
        Protocol::AnthropicMessages => &mut urls.anthropic_messages,
        Protocol::Gemini => &mut urls.gemini,
    };
    *slot = Some(url);
}
