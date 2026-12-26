//! The Gemini API of Google.

mod body;
mod contents;
mod stream;

use std::sync::Arc;

use fl_base::Result;
use fl_base::strings::encode_uri_component;
use fl_ports::ModelProvider;
use fl_provider_wire::{ProviderRuntime, normalize_base_url};

use crate::adapter::{Call, adapter};
use crate::compat::{api_model, request_headers, set_header};

const KEY: &str = "x-goog-api-key";

/// An adapter for the Gemini API. The model comes with each request.
pub fn create_gemini(runtime: ProviderRuntime) -> Arc<dyn ModelProvider> {
    adapter("gemini", runtime, |call| Box::pin(run(call)))
}

async fn run(call: Call) -> Result<()> {
    let Call {
        runtime, request, ..
    } = &call;
    let mut headers = request_headers(runtime, request)?;
    if let Some(key) = &runtime.api_key
        && !headers.contains_key(KEY)
    {
        set_header(&mut headers, KEY, key)?;
    }
    let url = format!(
        "{}/models/{}:streamGenerateContent?alt=sse",
        normalize_base_url(&runtime.base_url),
        encode_uri_component(api_model(request)),
    );
    let body = body::build_gemini_body(request, runtime)?;
    let response = call.post(&url, headers, body).await?;
    stream::read(&call, response).await
}
