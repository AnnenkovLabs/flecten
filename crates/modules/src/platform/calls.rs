//! What a module asks for while the core runs one of its services.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::js::{Request, number};
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::ToolResult;
use fl_events::event::LoopEvent;
use fl_events::provider::ModelRequest;
use fl_ports::{
    EventSink, ModelProvider, ModelStream, OnDrop, OnRateLimit, ServiceCall, ServiceLive,
    ServiceNext, ServiceReply, codes,
};
use futures_util::{StreamExt, TryStreamExt};
use serde_json::{Value, json};

use super::event;
use super::link::Link;
use super::remote::read_stream;
use crate::lock;

/// A call of the core to a service of the module.
pub(super) struct ActiveCall {
    pub service: String,
    /// Kept where a module may pass it on unchanged; null otherwise.
    pub input: Value,
    pub signal: Abort,
    pub live: ServiceLive,
    pub next: Option<ServiceNext>,
    /// Why the call fails although the module answered.
    pub fault: Mutex<Option<Error>>,
    /// Keeps the module loaded.
    pub _lease: OnDrop,
}

impl Link {
    /// Answers a request of the module.
    pub fn serve(
        self: &Arc<Self>,
        mut request: Request,
    ) -> BoxFuture<'static, Result<ServiceReply>> {
        let link = Arc::clone(self);
        Box::pin(async move {
            let params = &request.params;
            let call = number(params, "call").and_then(|id| link.call(id));
            match request.method.as_str() {
                "next" => {
                    let call = call.ok_or_else(ended)?;
                    let next = call.next.clone().ok_or_else(ended)?;
                    let input = match request.params.get_mut("input") {
                        Some(input) => input.take(),
                        None => call.input.clone(),
                    };
                    next(ServiceCall {
                        service: call.service.clone(),
                        input,
                        live: link.live(&request, call.live.clone()),
                        signal: request.signal,
                    })
                    .await
                }
                "require" => link.require(request, call).await,
                "provider.stream" => {
                    let live = call.map(|call| call.live.clone()).unwrap_or_default();
                    link.stream(request, live.provider.ok_or_else(ended)?)
                }
                "tool.run" => {
                    let result = run_tool(request, call.ok_or_else(ended)?).await?;
                    Ok(ServiceReply::Value(serde_json::to_value(result)?))
                }
                method => Err(Error::invalid(format!("Unknown method {method}"))),
            }
        })
    }

    /// Runs a service of another module or a replaced one of the harness. Inside a call it is the
    /// one that this call sees, even when it was reloaded since.
    async fn require(
        self: &Arc<Self>,
        mut request: Request,
        call: Option<Arc<ActiveCall>>,
    ) -> Result<ServiceReply> {
        let live = call.map(|call| call.live.clone()).unwrap_or_default();
        let services = live.services.clone();
        let services = services.unwrap_or_else(|| Arc::clone(&self.services));
        let text = |key: &str| {
            request
                .params
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        let service = text("service").to_owned();
        if services
            .signature(&service)
            .is_some_and(|known| known != text("signature"))
        {
            let text = format!("Incompatible service contract {service}");
            return Err(Error::new(codes::SERVICE, text));
        }
        let live = self.live(&request, live);
        let input = request
            .params
            .get_mut("input")
            .map(Value::take)
            .unwrap_or_default();
        let call = ServiceCall {
            service,
            input,
            signal: request.signal,
            live,
        };
        services.invoke(call, None).await
    }

    /// The live part of a call with what the module put in the place of ours.
    fn live(self: &Arc<Self>, request: &Request, mut live: ServiceLive) -> ServiceLive {
        let (id, params) = (request.id, &request.params);
        if params.get("emit").is_some() {
            let link = Arc::clone(self);
            let emit: EventSink = Arc::new(move |event: LoopEvent| {
                if let Ok(event) = event::to_wire(event) {
                    link.notify("emit", json!({ "id": id, "event": event }));
                }
            });
            live.emit = Some(emit);
        }
        if let Some(provider) = params.get("provider") {
            let text = |key| {
                provider
                    .get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .into()
            };
            live.provider = Some(Arc::new(ModuleProvider {
                id: text("id"),
                model: text("model"),
                link: Arc::clone(self),
                request: id,
            }));
        }
        let outer = live.stop.take();
        live.stop = Some(match outer {
            Some(outer) => Abort::any(&[outer, request.stop.clone()]),
            None => request.stop.clone(),
        });
        live
    }

    /// The provider of the call, asked by the module itself.
    fn stream(
        self: &Arc<Self>,
        mut request: Request,
        provider: Arc<dyn ModelProvider>,
    ) -> Result<ServiceReply> {
        let input = request
            .params
            .get_mut("request")
            .map(Value::take)
            .unwrap_or_default();
        let input: ModelRequest = fl_base::json::read(input)
            .map_err(|error| Error::invalid(format!("The model request is invalid: {error}")))?;
        let wants_limits = request.params.get("rateLimit") == Some(&Value::Bool(true));
        let (link, id) = (Arc::clone(self), request.id);
        let on_rate_limit: OnRateLimit = Arc::new(move |attempt, delay: Duration| {
            let delay = delay.as_millis() as u64;
            let params = json!({ "id": id, "attempt": attempt, "delayMs": delay });
            link.notify("rateLimit", params);
        });
        let events = provider.stream(input, request.signal, wants_limits.then_some(on_rate_limit));
        let values = events.map(|event| Ok(serde_json::to_value(event?)?));
        Ok(ServiceReply::Stream(values.boxed()))
    }

    /// Takes a message of the module that needs no answer.
    pub fn told(&self, method: &str, mut params: Value) {
        let Some(id) = number(&params, "id") else {
            return;
        };
        if method == "rateLimit" {
            let of = |key| number(&params, key).unwrap_or_default();
            if let Some(told) = self.rate_limit(id) {
                told(of("attempt") as u32, Duration::from_millis(of("delayMs")));
            }
            return;
        }
        let Some(call) = self.call(id) else {
            return;
        };
        match method {
            "emit" => {
                let event = params.get_mut("event").map(Value::take).unwrap_or_default();
                match (event::from_wire(event), &call.live.emit) {
                    (Ok(Some(event)), Some(emit)) => emit(event),
                    (Ok(_), _) => {}
                    (Err(error), _) => {
                        let why = &error.message;
                        let text = format!("Module {} sent an invalid event: {why}", self.owner);
                        let error = Error::new(super::MODULE_FAILED, text);
                        lock(&call.fault).get_or_insert_with(|| error.clone());
                        call.signal.abort(error);
                    }
                }
            }
            "progress" => {
                let context = call.live.context.as_ref();
                let Some(progress) = context.and_then(|context| context.progress.as_ref()) else {
                    return;
                };
                match params.get("text").and_then(Value::as_str) {
                    Some(text) => progress.output(text),
                    None => progress.alive(),
                }
            }
            _ => {}
        }
    }
}

fn ended() -> Error {
    Error::new(codes::SERVICE, "The call of this service has ended")
}

/// Runs a tool of the session as a call inside the running one.
async fn run_tool(mut request: Request, call: Arc<ActiveCall>) -> Result<ToolResult> {
    let context = call.live.context.clone();
    let context = context.and_then(|context| Some((context.tools.clone()?, context)));
    let Some((tools, mut context)) = context else {
        return Err(Error::new(
            codes::SERVICE,
            "This service has no tools to run",
        ));
    };
    let name = request
        .params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let Some(tool) = tools.resolve(name) else {
        let error = Some(format!("Unknown tool: {name}"));
        return Ok(ToolResult {
            error,
            ..ToolResult::default()
        });
    };
    if let Some(id) = request.params.get("id").and_then(Value::as_str) {
        context.call_id = Some(id.into());
    }
    context.signal = request.signal;
    let args = request
        .params
        .get_mut("args")
        .map(Value::take)
        .unwrap_or_default();
    Ok(tools.invoke(tool, args, context).await)
}

/// A provider that a module put in the place of the one it got.
struct ModuleProvider {
    id: String,
    model: String,
    link: Arc<Link>,
    /// The request that brought it.
    request: u64,
}

impl ModelProvider for ModuleProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn stream(
        &self,
        request: ModelRequest,
        signal: Abort,
        on_rate_limit: Option<OnRateLimit>,
    ) -> ModelStream {
        let (link, brought_by) = (Arc::clone(&self.link), self.request);
        let open = async move {
            let params = json!({ "id": brought_by, "request": request });
            read_stream(link, params, signal, on_rate_limit).await
        };
        futures_util::stream::once(open)
            .try_flatten()
            .map(|event| {
                fl_base::json::from_value(event?)
                    .map_err(|error| Error::invalid(format!("Invalid model event: {error}")))
            })
            .boxed()
    }
}
