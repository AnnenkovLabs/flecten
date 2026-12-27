//! OpenAI-compatible chat completions.

mod body;
mod cache;
mod calls;
mod chunk;
mod details;
mod receipt;
mod stream;
mod think;

use std::sync::Arc;

use fl_base::Result;
use fl_base::time::now_ms;
use fl_ports::ModelProvider;
use fl_provider_wire::{HeaderMap, ProviderRuntime, endpoint};

use crate::adapter::{Call, adapter};
use crate::compat::{authorize, cache_key, prompt_cache, request_headers, set_header};
use crate::schema::Warn;

/// An adapter for chat completions. The model comes with each request.
pub fn create_openai_chat(runtime: ProviderRuntime, warn: Warn) -> Arc<dyn ModelProvider> {
    adapter("openai-chat", runtime, move |call| {
        Box::pin(run(call, warn.clone()))
    })
}

async fn run(call: Call, warn: Warn) -> Result<()> {
    let headers = chat_headers(&call)?;
    let started = now_ms();
    let url = endpoint(&call.runtime.base_url, "/chat/completions");
    let body = body::build_chat_body(&call.request, &call.runtime, &warn)?;
    let response = call.post(&url, headers, body).await?;
    stream::read(&call, response, started).await
}

fn chat_headers(call: &Call) -> Result<HeaderMap> {
    let Call {
        runtime, request, ..
    } = call;
    let model = runtime.model_config(&request.model);
    let mut headers = request_headers(runtime, request)?;
    authorize(&mut headers, runtime)?;
    let is_direct = runtime.base_url.to_lowercase().contains("api.openai.com");
    if let Some(key) = cache_key(runtime, request)
        && prompt_cache(runtime, model).is_some()
        && !is_direct
        && !headers.contains_key("x-session-id")
    {
        set_header(&mut headers, "x-session-id", key)?;
    }
    Ok(headers)
}
