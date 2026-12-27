//! The Responses API of OpenAI, also behind a ChatGPT account.

mod body;
mod calls;
mod input;
mod stream;
mod video;

use std::sync::Arc;

use fl_base::Result;
use fl_ports::ModelProvider;
use fl_provider_wire::{HeaderMap, ProviderRuntime, endpoint};

use crate::adapter::{Call, adapter};
use crate::compat::{
    authorize, cache_key, prompt_cache, request_headers, set_header, supports_prompt_cache_key,
};
use crate::schema::Warn;

/// An adapter for the Responses API. The model comes with each request.
pub fn create_openai_responses(runtime: ProviderRuntime, warn: Warn) -> Arc<dyn ModelProvider> {
    adapter("openai-responses", runtime, move |call| {
        Box::pin(run(call, warn.clone()))
    })
}

async fn run(call: Call, warn: Warn) -> Result<()> {
    let headers = responses_headers(&call)?;
    let url = endpoint(&call.runtime.base_url, "/responses");
    let body = body::build_responses_body(&call.request, &call.runtime, &warn)?;
    let response = call.post(&url, headers, body).await?;
    stream::read(&call, response).await
}

fn responses_headers(call: &Call) -> Result<HeaderMap> {
    let Call {
        runtime, request, ..
    } = call;
    let model = runtime.model_config(&request.model);
    let mut headers = request_headers(runtime, request)?;
    authorize(&mut headers, runtime)?;
    let Some(key) = cache_key(runtime, request) else {
        return Ok(headers);
    };
    if prompt_cache(runtime, model).is_some() && supports_prompt_cache_key(runtime, model) {
        for name in ["session_id", "conversation_id"] {
            if !headers.contains_key(name) {
                set_header(&mut headers, name, key)?;
            }
        }
    }
    if runtime.account.is_some() {
        for name in ["session-id", "thread-id"] {
            set_header(&mut headers, name, key)?;
        }
    }
    Ok(headers)
}
