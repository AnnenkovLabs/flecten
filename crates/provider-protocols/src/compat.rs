//! What differs between providers that speak the same protocol, and the settings that say so.

use fl_base::Result;
use fl_base::hash::uuid;
use fl_base::json::stringify;
use fl_base::strings::trim;
use fl_config::{
    ModelCompat, ModelConfig, ModelVariant, PromptCacheTtl, ReasoningReplay, StructuredOutput,
};
use fl_events::message::AssistantMessage;
use fl_events::provider::{ModelRequest, StructuredOutputFormat};
use fl_provider_wire::{HeaderMap, ProviderRuntime, USER_AGENT, merge_headers};
use indexmap::IndexMap;
use serde_json::{Value, json};
use url::Url;

use crate::fields::JsonObject;

/// The id the API receives.
pub(crate) fn api_model(request: &ModelRequest) -> &str {
    request.api_model.as_deref().unwrap_or(&request.model)
}

/// A setting that a model may override.
pub(crate) fn model_compat<T>(
    model: Option<&ModelConfig>,
    read: impl FnOnce(&ModelCompat) -> Option<T>,
) -> Option<T> {
    read(model?.compat.as_ref()?)
}

pub(crate) fn variant_of<'a>(
    model: Option<&'a ModelConfig>,
    request: &ModelRequest,
) -> Option<&'a ModelVariant> {
    let name = request.variant.as_deref().filter(|name| !name.is_empty())?;
    model?.variants.as_ref()?.get(name)
}

/// The host of a provider address, in lower case.
pub(crate) fn host_of(base_url: &str) -> Option<String> {
    Url::parse(base_url).ok()?.host_str().map(str::to_lowercase)
}

/// Whether a provider is OpenCode, which wants a session and a client in every request.
pub(crate) fn is_open_code(provider_id: &str, base_url: &str) -> bool {
    matches!(provider_id, "opencode" | "opencode-go")
        || host_of(base_url)
            .is_some_and(|host| host == "opencode.ai" || host.ends_with(".opencode.ai"))
}

pub(crate) fn is_open_router(runtime: &ProviderRuntime) -> bool {
    runtime.provider_id == "openrouter" || runtime.base_url.contains("openrouter.ai")
}

/// Sets a header, whatever the case of one that is already there.
pub(crate) fn set_header(headers: &mut HeaderMap, name: &str, value: &str) -> Result<()> {
    merge_headers(
        headers,
        &IndexMap::from([(name.to_owned(), value.to_owned())]),
    )
}

/// The key that keeps the requests of one chat on one prompt cache.
pub(crate) fn cache_key<'a>(
    runtime: &'a ProviderRuntime,
    request: &'a ModelRequest,
) -> Option<&'a str> {
    let filled = |key: &'a Option<String>| key.as_deref().filter(|key| !key.is_empty());
    filled(&request.prompt_cache_key).or_else(|| filled(&runtime.config.prompt_cache_key))
}

/// The headers of the provider, of the model and of the variant, the later ones winning.
pub(crate) fn request_headers(
    runtime: &ProviderRuntime,
    request: &ModelRequest,
) -> Result<HeaderMap> {
    let model = runtime.model_config(&request.model);
    let mut headers = runtime.headers.clone();
    let own = model.and_then(|model| model.headers.as_ref());
    let variant = variant_of(model, request).and_then(|variant| variant.headers.as_ref());
    for source in [own, variant].into_iter().flatten() {
        merge_headers(&mut headers, source)?;
    }
    if is_open_code(&runtime.provider_id, &runtime.base_url) {
        // OpenCode Go refuses requests without a session of the conversation and a client name.
        if !headers.contains_key("x-opencode-session") {
            let session = cache_key(runtime, request)
                .map_or_else(|| format!("flecten:{}", uuid()), str::to_owned);
            set_header(&mut headers, "x-opencode-session", &session)?;
        }
        if !headers.contains_key("user-agent") {
            set_header(&mut headers, "user-agent", USER_AGENT)?;
        }
    }
    Ok(headers)
}

/// Sends the key as a bearer token, unless the settings bring their own authorization.
pub(crate) fn authorize(headers: &mut HeaderMap, runtime: &ProviderRuntime) -> Result<()> {
    match &runtime.api_key {
        Some(key) if !headers.contains_key("authorization") => {
            set_header(headers, "authorization", &format!("Bearer {key}"))
        }
        _ => Ok(()),
    }
}

pub(crate) fn supports_prompt_cache_key(
    runtime: &ProviderRuntime,
    model: Option<&ModelConfig>,
) -> bool {
    let has_key = runtime.config.prompt_cache_key.as_ref();
    let url = runtime.base_url.to_lowercase();
    has_key.is_some_and(|key| !key.is_empty())
        || model.is_some_and(|model| model.prompt_cache == Some(true))
        || model_compat(model, |compat| compat.prompt_caching) == Some(true)
        || runtime.provider_id == "openai"
        || ["api.openai.com", "chatgpt.com", "openai.azure.com"]
            .iter()
            .any(|host| url.contains(host))
}

/// Writes the extra fields of the settings into a body. They win over the fields of the request.
pub(crate) fn add_extra_fields(
    body: &mut JsonObject,
    runtime: &ProviderRuntime,
    model: Option<&ModelConfig>,
    request: &ModelRequest,
) {
    let sources = [
        runtime.config.extra_body.as_ref(),
        model.and_then(|model| model.extra_body.as_ref()),
        variant_of(model, request).and_then(|variant| variant.body.as_ref()),
    ];
    for (key, value) in sources.into_iter().flatten().flatten() {
        body.insert(key.clone(), value.clone());
    }
}

pub(crate) fn parallel_tools(
    runtime: &ProviderRuntime,
    model: Option<&ModelConfig>,
    request: &ModelRequest,
) -> Option<bool> {
    model
        .and_then(|model| model.parallel_tool_calls)
        .or(runtime.config.parallel_tool_calls)
        .or(request.parallel_tool_calls)
}

pub(crate) fn strict_tools(runtime: &ProviderRuntime, model: Option<&ModelConfig>) -> bool {
    model_compat(model, |compat| compat.strict_tools).unwrap_or(runtime.config.strict_tools)
}

/// How long the prompt cache of a request lives, or nothing when it is off.
pub(crate) fn prompt_cache(
    runtime: &ProviderRuntime,
    model: Option<&ModelConfig>,
) -> Option<PromptCacheTtl> {
    let is_on = model_compat(model, |compat| compat.prompt_caching)
        .unwrap_or(runtime.config.prompt_caching);
    if !is_on || model.is_some_and(|model| model.prompt_cache == Some(false)) {
        return None;
    }
    let ttl = model_compat(model, |compat| compat.prompt_cache_ttl);
    Some(
        ttl.or(runtime.config.prompt_cache_ttl)
            .unwrap_or(PromptCacheTtl::FiveMinutes),
    )
}

/// Whether another server sealed the thinking of an answer: its signatures and encrypted
/// reasoning mean nothing here, and the request would be refused.
pub(crate) fn from_elsewhere(message: &AssistantMessage, server: &str) -> bool {
    let data = message.provider_data.as_ref();
    let own = data.and_then(|data| data.get("server")?.as_str());
    own.is_some_and(|own| own != server)
}

/// The mark that ends a cached prefix for Claude.
pub(crate) fn cache_control(ttl: PromptCacheTtl) -> Value {
    match ttl {
        PromptCacheTtl::FiveMinutes => json!({ "type": "ephemeral" }),
        PromptCacheTtl::OneHour => json!({ "type": "ephemeral", "ttl": "1h" }),
    }
}

/// How earlier reasoning goes back to a chat endpoint.
pub(crate) fn replay_mode(
    runtime: &ProviderRuntime,
    model: Option<&ModelConfig>,
) -> ReasoningReplay {
    let configured = model_compat(model, |compat| compat.reasoning_replay)
        .unwrap_or(runtime.config.reasoning_replay);
    let host = host_of(&runtime.base_url);
    // By address too: the same server added under a name of the user's own is as strict.
    let is = |id: &str, domain: &str| runtime.provider_id == id || host.as_deref() == Some(domain);
    match configured {
        ReasoningReplay::Auto
            if is("groq", "api.groq.com") || is("cerebras", "api.cerebras.ai") =>
        {
            ReasoningReplay::Alias
        }
        // Mistral refuses either field.
        ReasoningReplay::Auto if is("mistral", "api.mistral.ai") => ReasoningReplay::Never,
        ReasoningReplay::Auto => ReasoningReplay::Always,
        configured => configured,
    }
}

/// What these vendors want in place of reasoning that a message of the model does not have.
pub(crate) fn empty_reasoning(runtime: &ProviderRuntime) -> Option<&'static str> {
    if runtime.provider_id == "deepseek" || runtime.base_url.contains("deepseek") {
        Some("")
    } else if runtime.provider_id == "moonshotai" || runtime.base_url.contains("moonshot") {
        Some(" ")
    } else {
        None
    }
}

/// The schema the answer must follow: of the request, else of the model.
pub(crate) fn response_format(
    request: &ModelRequest,
    model: Option<&ModelConfig>,
) -> Option<StructuredOutputFormat> {
    if let Some(format) = &request.response_format {
        return Some(format.clone());
    }
    match model?.structured_output.as_ref()? {
        StructuredOutput::Format(format) => Some(StructuredOutputFormat {
            name: format.name.clone(),
            schema: format.schema.clone(),
            strict: format.strict,
        }),
        StructuredOutput::Supported(_) => None,
    }
}

/// The part of the system prompt that changes between turns, when it says something.
pub(crate) fn dynamic_system(request: &ModelRequest) -> Option<&str> {
    let text = request.system_dynamic.as_deref()?;
    Some(trim(text)).filter(|text| !text.is_empty())
}

/// Both parts of the system prompt as one text.
pub(crate) fn whole_system(request: &ModelRequest) -> String {
    let stable = Some(request.system.as_str()).filter(|text| !text.is_empty());
    let parts: Vec<&str> = stable.into_iter().chain(dynamic_system(request)).collect();
    parts.join("\n\n")
}

/// The arguments of a call as text; none are an empty object.
pub(crate) fn call_arguments(args: &Value) -> String {
    match args {
        Value::Null => "{}".to_owned(),
        args => stringify(args),
    }
}
