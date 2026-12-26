//! Calls of the core to the services of a module.

use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::js::value_of;
use fl_base::{Abort, BoxFuture, Error, Result, abortable, task};
use fl_ports::{
    HarnessService, OnDrop, OnRateLimit, RunBudget, ServiceCall, ServiceHandler, ServiceLayer,
    ServiceLive, ServiceNext, ServiceReply,
};
use futures_util::StreamExt;
use futures_util::stream::{self, BoxStream};
use serde_json::{Map, Value, json};

use super::calls::ActiveCall;
use super::layer::PlatformLayer;
use super::link::Link;
use crate::lock;

/// How often a run is checked for a used up limit, which its module learns of.
const BUDGET_CHECK: Duration = Duration::from_secs(1);

/// One registration of a module.
pub(super) struct RemoteService {
    pub layer: PlatformLayer,
    /// Its place in the list that the module gave.
    pub index: usize,
}

impl ServiceHandler for RemoteService {
    fn call(
        &self,
        call: ServiceCall,
        next: Option<ServiceNext>,
    ) -> BoxFuture<'static, Result<ServiceReply>> {
        let lease = self.layer.acquire(true);
        let (link, index) = (Arc::clone(self.layer.link()), self.index);
        Box::pin(async move {
            let signal = call.signal.child();
            // The module goes on until it has noticed the signal and stays loaded that long, also
            // when nobody waits for it any more.
            let given_up = signal.clone();
            let given_up = OnDrop::new(Box::new(move || given_up.cancel()));
            let call = ServiceCall {
                signal: signal.clone(),
                ..call
            };
            let work = run(link, index, call, next, lease?);
            let reply = task::detached("module service", Box::pin(work));
            let reply = abortable(reply, &signal).await?;
            given_up.forget();
            Ok(reply)
        })
    }
}

async fn run(
    link: Arc<Link>,
    index: usize,
    call: ServiceCall,
    next: Option<ServiceNext>,
    lease: OnDrop,
) -> Result<ServiceReply> {
    let ServiceCall {
        service,
        input,
        signal,
        live,
    } = call;
    let id = link.next_id();
    let live_fields = fields(&service, &input, &live);
    // A wrapper of the model usually hands on the request, which holds the whole conversation.
    let passes_on = next.is_some() && service == HarnessService::Model.as_str();
    let kept = if passes_on {
        input.clone()
    } else {
        Value::Null
    };
    let call = Arc::new(ActiveCall {
        service,
        input: kept,
        signal: signal.clone(),
        live,
        next,
        fault: Mutex::new(None),
        _lease: lease,
    });
    link.add_call(id, Arc::clone(&call));
    let params = json!({ "registration": index, "input": input, "live": live_fields });
    let reply = link.ask(id, "call", params);
    let running = Running {
        link,
        id,
        signal,
        call: Some(Arc::clone(&call)),
        streams: false,
    };
    let reply = running.wait(reply).await?;
    if let Some(fault) = lock(&call.fault).take() {
        return Err(fault);
    }
    Ok(running.reply(reply))
}

/// What the module sees of the live part of a call.
fn fields(service: &str, input: &Value, live: &ServiceLive) -> Value {
    let mut fields = Map::new();
    if let Some(provider) = &live.provider {
        let provider = json!({ "id": provider.id(), "model": provider.model() });
        fields.insert("provider".into(), provider);
    }
    if live.stop.as_ref().is_some_and(Abort::is_aborted) {
        fields.insert("stopped".into(), true.into());
    }
    if let Some(context) = &live.context {
        let tools = context.tools.as_ref();
        let mut seen = json!({
            "sessionId": &*context.session_id,
            "cwd": context.cwd.to_string_lossy(),
            "logDir": context.log_dir.to_string_lossy(),
            "tools": tools.map(|tools| tools.names()).unwrap_or_default(),
        });
        if let Some(call_id) = &context.call_id {
            seen["callId"] = json!(&**call_id);
        }
        fields.insert("context".into(), seen);
        if let Some(text) = budget(service, live).and_then(|budget| budget.stop_reason()) {
            fields.insert("budget".into(), text.into());
        }
        if service == HarnessService::Tool.as_str() {
            let name = input
                .get("tool")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let tool = tools.and_then(|tools| tools.resolve(name)).map(|tool| {
                let spec = tool.spec();
                json!({
                    "name": spec.name, "description": spec.description,
                    "parameters": spec.parameters, "source": spec.source,
                    "mutating": spec.mutating,
                })
            });
            let unknown = || json!({ "name": name, "description": "", "parameters": {} });
            fields.insert("tool".into(), tool.unwrap_or_else(unknown));
        }
    }
    fields.into()
}

fn budget(service: &str, live: &ServiceLive) -> Option<Arc<dyn RunBudget>> {
    let context = live.context.as_ref()?;
    (service == HarnessService::Agent.as_str()).then(|| context.task_budget.clone())?
}

/// Opens a stream of a provider that a module brought.
pub(super) async fn read_stream(
    link: Arc<Link>,
    params: Value,
    signal: Abort,
    on_rate_limit: Option<OnRateLimit>,
) -> Result<BoxStream<'static, Result<Value>>> {
    let id = link.next_id();
    if let Some(told) = on_rate_limit {
        link.set_rate_limit(id, told);
    }
    let reply = link.ask(id, "provider.stream", params);
    let running = Running {
        link,
        id,
        signal,
        call: None,
        streams: false,
    };
    let reply = running.wait(reply).await?;
    match running.reply(reply) {
        ServiceReply::Stream(events) => Ok(events),
        ServiceReply::Value(_) => Err(Error::invalid("The provider gave no stream of events")),
    }
}

/// A request to the module until its answer, or the stream it answered with, has ended.
struct Running {
    link: Arc<Link>,
    id: u64,
    signal: Abort,
    call: Option<Arc<ActiveCall>>,
    /// The stream goes on.
    streams: bool,
}

impl Running {
    /// Waits for the answer and tells the module meanwhile what changes for it.
    async fn wait(&self, reply: BoxFuture<'static, Result<Value>>) -> Result<Value> {
        let live = self.call.as_ref().map(|call| (&call.service, &call.live));
        let budget = live.and_then(|(service, live)| budget(service, live));
        let stop = live.and_then(|(_, live)| live.stop.clone());
        let (cancel, stop) = (pin!(self.signal.cancelled()), pin!(cancelled(stop)));
        let (mut reply, mut cancel, mut stop) = (reply, cancel, stop);
        let mut check = tokio::time::interval(BUDGET_CHECK);
        let (mut told_cancel, mut told_stop, mut told_budget) = (false, false, false);
        loop {
            tokio::select! {
                biased;
                result = &mut reply => return result,
                _ = &mut cancel, if !told_cancel => {
                    told_cancel = true;
                    self.cancel();
                }
                () = &mut stop, if !told_stop => {
                    told_stop = true;
                    self.link.notify("stop", json!({ "id": self.id }));
                }
                _ = check.tick(), if budget.is_some() && !told_budget => {
                    let text = budget.as_ref().and_then(|budget| budget.stop_reason());
                    if let Some(text) = text {
                        told_budget = true;
                        self.link.notify("budget", json!({ "id": self.id, "text": text }));
                    }
                }
            }
        }
    }

    fn cancel(&self) {
        let reason = self.signal.reason().unwrap_or_else(Error::cancelled);
        self.link.cancel_own(self.id, &reason);
    }

    fn reply(mut self, reply: Value) -> ServiceReply {
        if reply.get("stream") != Some(&Value::Bool(true)) {
            return ServiceReply::Value(value_of(reply));
        }
        self.streams = true;
        let events = stream::unfold(Some(self), |running| async move {
            let mut running = running?;
            let ask = running.link.ask(
                running.link.next_id(),
                "stream.next",
                json!({ "id": running.id }),
            );
            match abortable(ask, &running.signal).await {
                Ok(item) if item.get("done") != Some(&Value::Bool(true)) => {
                    Some((Ok(value_of(item)), Some(running)))
                }
                Ok(_) => {
                    running.streams = false;
                    None
                }
                Err(error) => Some((Err(error), None)),
            }
        });
        ServiceReply::Stream(events.boxed())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.streams {
            if self.signal.is_aborted() {
                self.cancel();
            }
            self.link.notify("stream.return", json!({ "id": self.id }));
        }
        self.link.forget(self.id);
    }
}

async fn cancelled(signal: Option<Abort>) {
    match signal {
        Some(signal) => drop(signal.cancelled().await),
        None => std::future::pending().await,
    }
}
