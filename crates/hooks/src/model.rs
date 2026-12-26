//! A request to a model sent through the modules that wrap or replace that step.

use std::sync::Arc;

use fl_base::{Abort, Error, Result};
use fl_events::provider::{ModelEvent, ModelRequest, ProviderResponse};
use fl_ports::{
    HarnessService, ModelProvider, ModelServiceInput, ModelStream, OnRateLimit, ServiceCall,
    ServiceLive, ServiceNext, ServiceReply, Services,
};
use fl_proto::Validate;
use futures_util::stream::{self, StreamExt, TryStreamExt};
use serde_json::Value;

fn json<T: serde::Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value).map_err(|error| Error::internal(error.to_string()))
}

fn invalid(detail: impl std::fmt::Display) -> Error {
    Error::invalid(format!("A model service sent an invalid event: {detail}"))
}

/// An event as it came from a module, checked.
fn checked(value: Value) -> Result<ModelEvent> {
    let mut event: ModelEvent = fl_base::json::from_value(value).map_err(invalid)?;
    let check =
        |response: &mut Box<ProviderResponse>| response.validate("response").map_err(invalid);
    match &mut event {
        ModelEvent::ToolCall { name, .. } if name.is_empty() => {
            return Err(invalid("a tool call without a name"));
        }
        ModelEvent::Response { response } => check(response)?,
        ModelEvent::Done {
            response: Some(response),
            ..
        } => check(response)?,
        _ => {}
    }
    Ok(event)
}

/// The built-in step: the request goes to the provider, its cached prefix unchanged.
fn built_in(
    original: Arc<ModelRequest>,
    provider: Arc<dyn ModelProvider>,
    on_rate_limit: Option<OnRateLimit>,
) -> ServiceNext {
    Arc::new(move |call: ServiceCall| {
        let original = Arc::clone(&original);
        let target = call.live.provider.unwrap_or_else(|| Arc::clone(&provider));
        let on_rate_limit = on_rate_limit.clone();
        Box::pin(async move {
            let next: ModelServiceInput = fl_base::json::read(call.input)
                .map_err(|error| Error::invalid(format!("Invalid model request: {error}")))?;
            let next = next.request;
            if next.system != original.system
                || next.tools != original.tools
                || next.messages != original.messages
            {
                return Err(Error::invalid(
                    "Model services must preserve the cacheable system, tool and history prefix",
                ));
            }
            let events = target.stream(next, call.signal, on_rate_limit);
            let values = events.map(|event| event.and_then(|event| json(&event)));
            Ok(ServiceReply::Stream(Box::pin(values)))
        })
    })
}

/// `provider.stream`, through the model service when a module takes part in it.
pub fn service_model_stream(
    provider: Arc<dyn ModelProvider>,
    request: ModelRequest,
    signal: Abort,
    services: Option<Arc<dyn Services>>,
    on_rate_limit: Option<OnRateLimit>,
) -> ModelStream {
    let id = HarnessService::Model.as_str();
    let Some(services) = services.filter(|services| services.has(id)) else {
        return provider.stream(request, signal, on_rate_limit);
    };
    let original = Arc::new(request);
    let input = json(&ModelServiceInput {
        request: ModelRequest::clone(&original),
        provider: provider.id().to_owned(),
    });
    let fallback = built_in(original, Arc::clone(&provider), on_rate_limit);
    let abort = signal.clone();
    let started = async move {
        let live = ServiceLive {
            provider: Some(provider),
            ..ServiceLive::default()
        };
        let call = ServiceCall::new(HarnessService::Model, input?, abort.clone(), live);
        let reply = fl_base::abortable(services.invoke(call, Some(fallback)), &abort).await?;
        match reply {
            ServiceReply::Stream(events) => Ok(events),
            ServiceReply::Value(_) => Err(invalid("a value instead of a stream")),
        }
    };
    let events = stream::once(started).try_flatten().boxed();
    // The stream is dropped with its first error, which also stops a module that ignores the signal.
    let guarded = stream::unfold(Some((events, signal)), |state| async move {
        let (mut events, signal) = state?;
        let item = tokio::select! {
            biased;
            reason = signal.cancelled() => Err(reason),
            item = events.next() => item?.and_then(checked),
        };
        let rest = item.is_ok().then_some((events, signal));
        Some((item, rest))
    });
    Box::pin(guarded)
}
