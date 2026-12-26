//! Names: which ids are chat models, and what to call a provider known only by its address.

use std::net::Ipv4Addr;

use fl_base::strings::is_ipv4;
use fl_proto::model_name::format_model_name;

// ponytail: name markers stand in for modalities when a listing has none. A catalog entry
// with output modalities decides by them as well.
const NON_CHAT_MARKERS: [&str; 21] = [
    "embed",
    "whisper",
    "tts",
    "dall-e",
    "gpt-image",
    "image-gen",
    "-image",
    "imagen",
    "veo-",
    "nano-banana",
    "transcribe",
    "moderation",
    "rerank",
    "clip",
    "stable-diffusion",
    "sdxl",
    "flux",
    "guard",
    "classifier",
    "ocr",
    "audio",
];

/// Whether a model answers in text and is meant for conversation.
pub fn is_chat_model(id: &str, output_modalities: &[String]) -> bool {
    let lower = id.to_lowercase();
    !NON_CHAT_MARKERS.iter().any(|marker| lower.contains(marker))
        && (output_modalities.is_empty() || output_modalities.iter().any(|kind| kind == "text"))
}

fn known_name(label: &str) -> Option<&'static str> {
    Some(match label {
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "google" => "Google",
        "openrouter" => "OpenRouter",
        "deepseek" => "DeepSeek",
        "moonshotai" => "Moonshot AI",
        "zai" => "Z.AI",
        "alibaba" => "Alibaba",
        "groq" => "Groq",
        "cerebras" => "Cerebras",
        "ollama" => "Ollama",
        _ => return None,
    })
}

/// A provider name guessed from the host of its address.
pub fn provider_name_from_url(base_url: &str) -> String {
    let parsed = url::Url::parse(base_url).ok();
    let Some(host) = parsed.as_ref().and_then(url::Url::host_str) else {
        return "Custom provider".to_owned();
    };
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host == "localhost" || is_ipv4(host) || host.parse::<Ipv4Addr>().is_ok() {
        return "Local".to_owned();
    }
    let labels: Vec<&str> = host.split('.').filter(|label| !label.is_empty()).collect();
    let label = labels
        .len()
        .checked_sub(2)
        .map_or_else(|| labels.first(), |at| labels.get(at));
    match label {
        None => "Custom provider".to_owned(),
        Some(label) => known_name(&label.to_lowercase())
            .map_or_else(|| format_model_name(label), str::to_owned),
    }
}
