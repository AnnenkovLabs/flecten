//! What the four protocols share: the adapter as a provider, sending a request, and the errors
//! inside its answer.

use std::sync::Arc;
use std::time::Duration;

use fl_base::json;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::provider::{ModelEvent, ModelRequest, StopReason};
use fl_events::usage::Usage;
use fl_ports::{ModelProvider, ModelStream, OnRateLimit};
use fl_provider_wire::{
    Emitter, HeaderMap, HttpResponse, PostOptions, ProviderRuntime, SseMessage, model_stream,
    parse_sse, post_stream, read_stream_failure, stream_failed,
};
use futures_util::stream::BoxStream;
use serde_json::Value;

use crate::fields::JsonObject;

/// One request on its way to a model.
pub(crate) struct Call {
    pub runtime: ProviderRuntime,
    pub request: ModelRequest,
    pub signal: Abort,
    pub events: Emitter,
    on_rate_limit: Option<OnRateLimit>,
}

type Run = dyn Fn(Call) -> BoxFuture<'static, Result<()>> + Send + Sync;

struct Adapter {
    id: &'static str,
    runtime: ProviderRuntime,
    run: Arc<Run>,
}

pub(crate) fn adapter(
    id: &'static str,
    runtime: ProviderRuntime,
    run: impl Fn(Call) -> BoxFuture<'static, Result<()>> + Send + Sync + 'static,
) -> Arc<dyn ModelProvider> {
    Arc::new(Adapter {
        id,
        runtime,
        run: Arc::new(run),
    })
}

impl ModelProvider for Adapter {
    fn id(&self) -> &str {
        self.id
    }

    /// The registry knows the model of a chat; an adapter serves any.
    fn model(&self) -> &str {
        ""
    }

    fn stream(
        &self,
        request: ModelRequest,
        signal: Abort,
        on_rate_limit: Option<OnRateLimit>,
    ) -> ModelStream {
        let (runtime, run) = (self.runtime.clone(), self.run.clone());
        model_stream(Box::new(move |events| {
            run(Call {
                runtime,
                request,
                signal,
                events,
                on_rate_limit,
            })
        }))
    }
}

impl Call {
    pub fn emit(&self, event: ModelEvent) {
        self.events.emit(event);
    }

    pub fn text(&self, delta: &str) {
        let delta = delta.to_owned();
        self.emit(ModelEvent::Text { delta });
    }

    pub fn reasoning(&self, delta: &str) {
        let delta = delta.to_owned();
        self.emit(ModelEvent::Reasoning { delta });
    }

    /// The name of a call that the model writes, or the next piece of its arguments.
    pub fn progress(&self, index: u64, name: Option<&str>, delta: Option<&str>) {
        self.emit(ModelEvent::ToolCallProgress {
            index,
            name: name.map(str::to_owned),
            delta: delta.map(str::to_owned),
        });
    }

    pub fn usage(&self, usage: Usage) {
        self.emit(ModelEvent::Usage {
            provider: None,
            model: None,
            attempt_id: None,
            usage,
        });
    }

    pub fn done(&self, reason: StopReason) {
        self.emit(ModelEvent::Done {
            reason,
            response: None,
        });
    }

    pub async fn post(
        &self,
        url: &str,
        headers: HeaderMap,
        body: JsonObject,
    ) -> Result<HttpResponse> {
        let mut options = PostOptions::new(url, Value::Object(body), self.runtime.fetch.clone());
        options.headers = headers;
        options.on_rate_limit = self.on_rate_limit.clone();
        options.scope = Some(self.runtime.quota_scope(&self.request));
        let transport = self.runtime.config.transport.as_ref();
        if let Some(retries) = transport.and_then(|transport| transport.retries) {
            options.retries = u32::try_from(retries).unwrap_or(u32::MAX);
        }
        post_stream(options, &self.signal).await
    }

    /// The server-sent events of an answer.
    pub fn frames(&self, response: HttpResponse) -> BoxStream<'static, Result<SseMessage>> {
        let transport = self.runtime.config.transport.as_ref();
        let idle = transport.and_then(|transport| transport.idle_timeout_ms);
        parse_sse(
            response.body,
            Some(self.signal.clone()),
            idle.map(Duration::from_millis),
        )
    }

    /// The error of an event that reports one.
    pub fn failure(&self, payload: &Value, fallback: &str) -> Error {
        let scope = self.runtime.quota_scope(&self.request);
        stream_failed(&read_stream_failure(payload, fallback, &scope))
    }
}

/// The object in a frame; everything else in a stream is skipped.
pub(crate) fn frame_object(frame: &SseMessage) -> Option<JsonObject> {
    match json::parse(&frame.data) {
        Ok(Value::Object(event)) => Some(event),
        _ => None,
    }
}

/// The type of an event: its own field, else the name of the frame.
pub(crate) fn event_type<'a>(frame: &'a SseMessage, event: &'a JsonObject) -> &'a str {
    event
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or(&frame.event)
}

/// Whether an event of the Responses or the Messages API reports a failure.
pub(crate) fn is_error_event(kind: &str, event: &JsonObject) -> bool {
    kind == "error" || (kind.is_empty() && event.get("error").is_some_and(Value::is_object))
}
