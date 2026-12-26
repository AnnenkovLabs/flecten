//! The Messages API of Anthropic.

mod blocks;
mod body;
mod deferred;
mod messages;
mod refused;
mod stream;

use std::sync::Arc;

use fl_base::Result;
use fl_config::PromptCacheTtl;
use fl_ports::ModelProvider;
use fl_provider_wire::{HeaderMap, HeaderValue, ProviderRuntime, endpoint};
use serde_json::Value;

use self::body::{AnthropicBody, build_anthropic_body};
use self::refused::{is_refusal, refuse_thinking};
use crate::adapter::{Call, adapter};
use crate::compat::{
    cache_key, prompt_cache, request_headers, response_format, set_header, strict_tools,
};
use crate::fields::{JsonObject, list};

const BETA: &str = "anthropic-beta";

/// An adapter for the Messages API. The model comes with each request.
pub fn create_anthropic(runtime: ProviderRuntime) -> Arc<dyn ModelProvider> {
    adapter("anthropic-messages", runtime, |call| Box::pin(run(call)))
}

async fn run(call: Call) -> Result<()> {
    let build = || build_anthropic_body(&call.request, &call.runtime);
    let body = build()?;
    let headers = anthropic_headers(&call, &body)?;
    let url = endpoint(&call.runtime.base_url, "/v1/messages");
    let response = match call.post(&url, headers.clone(), body.fields).await {
        // The body that was refused can hold large images, so it is built again and not kept.
        Err(error) if is_refusal(&error) && refuse_thinking(&build()?.fields) => {
            call.post(&url, headers, build()?.fields).await?
        }
        response => response?,
    };
    stream::read(&call, response).await
}

fn anthropic_headers(call: &Call, body: &AnthropicBody) -> Result<HeaderMap> {
    let Call {
        runtime, request, ..
    } = call;
    let model = runtime.model_config(&request.model);
    let mut headers = request_headers(runtime, request)?;
    if !headers.contains_key("anthropic-version") {
        headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
    }
    let has_key = headers.contains_key("x-api-key") || headers.contains_key("authorization");
    if let Some(key) = runtime.api_key.as_ref().filter(|_| !has_key) {
        set_header(&mut headers, "x-api-key", key)?;
    }
    let cache = prompt_cache(runtime, model);
    let is_direct = runtime
        .base_url
        .to_lowercase()
        .contains("api.anthropic.com");
    if let Some(key) = cache_key(runtime, request)
        && cache.is_some()
        && !is_direct
        && !headers.contains_key("x-session-id")
    {
        set_header(&mut headers, "x-session-id", key)?;
    }

    let any = |key: &str, test: &dyn Fn(&JsonObject) -> bool| {
        let mut items = list(&body.fields, key).into_iter().flatten();
        items.any(|item| item.as_object().is_some_and(test))
    };
    let has_new_level = any("messages", &|message| {
        message.get("role") == Some(&"system".into())
    });
    let has_deferred = any("tools", &|tool| {
        tool.get("defer_loading") == Some(&Value::Bool(true))
    });
    let interleaves = model.is_none_or(|model| model.interleaved_reasoning != Some(false));
    let is_structured = response_format(request, model).is_some() || strict_tools(runtime, model);
    let betas = [
        (has_new_level, "mid-conversation-output-config-2026-07-01"),
        (
            body.has_budget && interleaves,
            "interleaved-thinking-2025-05-14",
        ),
        (is_structured, "structured-outputs-2025-11-13"),
        (
            cache == Some(PromptCacheTtl::OneHour),
            "extended-cache-ttl-2025-04-11",
        ),
        (has_deferred, "advanced-tool-use-2025-11-20"),
    ];
    add_betas(&mut headers, &betas)?;
    Ok(headers)
}

/// Adds the names that apply to the ones from the settings, each once.
fn add_betas(headers: &mut HeaderMap, betas: &[(bool, &str)]) -> Result<()> {
    if !betas.iter().any(|(applies, _)| *applies) {
        return Ok(());
    }
    let own = headers.get(BETA).and_then(|value| value.to_str().ok());
    let mut names: Vec<&str> = Vec::new();
    let new = betas
        .iter()
        .filter(|(applies, _)| *applies)
        .map(|(_, name)| *name);
    for name in own
        .into_iter()
        .flat_map(|own| own.split(','))
        .map(str::trim)
        .chain(new)
    {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let value = names.join(",");
    set_header(headers, BETA, &value)
}
