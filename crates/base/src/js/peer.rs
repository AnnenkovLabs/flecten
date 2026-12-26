//! JSON-RPC with a helper process over its pipes; `docs/RUST-JS-HOST.md` has the messages.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::{Abort, BoxFuture, Code, Error, Result, abortable, codes, task};

/// Errors that the helper may throw on, kept so that they arrive as they were.
const KEPT_ERRORS: usize = 64;

type JsonStream = BoxStream<'static, Result<Value>>;

/// What the core does for a helper.
pub trait Service: Send + Sync {
    fn answer(self: Arc<Self>, request: Request) -> BoxFuture<'static, Result<Answer>>;

    /// Takes a message that needs no answer.
    fn notified(&self, method: &str, params: Value);

    /// Why the running request of the core with this id was stopped: a request that the helper made
    /// for it ends for the same reason.
    fn stopped(&self, _call: u64) -> Option<Error> {
        None
    }
}

/// A request of the helper.
pub struct Request {
    pub id: u64,
    pub method: String,
    pub params: Value,
    pub signal: Abort,
    /// Fires when a run should finish its step.
    pub stop: Abort,
}

pub enum Answer {
    Value(Value),
    Stream(JsonStream),
}

/// The core's end of the pipes.
pub struct Peer {
    service: OnceLock<Weak<dyn Service>>,
    /// The code of an error that the helper itself made.
    failed: Code,
    lines: Mutex<Option<mpsc::UnboundedSender<String>>>,
    last_id: AtomicU64,
    state: Mutex<State>,
    /// Fires with the reason once the process has ended.
    pub ended: Abort,
}

#[derive(Default)]
struct State {
    pending: HashMap<u64, oneshot::Sender<Result<Value>>>,
    served: HashMap<u64, Served>,
    errors: VecDeque<(u64, Error)>,
}

/// A request of the helper while its answer, or the stream it was answered with, goes on.
struct Served {
    signal: Abort,
    stop: Abort,
    /// The request of the core it belongs to.
    parent: Option<u64>,
    stream: Option<Arc<tokio::sync::Mutex<JsonStream>>>,
}

#[derive(Deserialize)]
struct Incoming {
    id: Option<u64>,
    method: Option<String>,
    #[serde(default)]
    params: Value,
    #[serde(default)]
    result: Value,
    error: Option<Failure>,
}

#[derive(Deserialize)]
struct Failure {
    message: String,
    #[serde(default)]
    data: Value,
}

impl Peer {
    pub(super) fn new(failed: Code, lines: mpsc::UnboundedSender<String>) -> Arc<Self> {
        Arc::new(Self {
            service: OnceLock::new(),
            failed,
            lines: Mutex::new(Some(lines)),
            last_id: AtomicU64::new(0),
            state: Mutex::default(),
            ended: Abort::new(),
        })
    }

    /// Names who answers the helper. It asks nothing before the core has asked something.
    pub fn serve_with(&self, service: Weak<dyn Service>) {
        let _ = self.service.set(service);
    }

    fn service(&self) -> Option<Arc<dyn Service>> {
        self.service.get().and_then(Weak::upgrade)
    }

    pub fn next_id(&self) -> u64 {
        self.last_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.write(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// Sends a request at once; the future gives the whole result.
    pub fn ask(&self, id: u64, method: &str, params: Value) -> BoxFuture<'static, Result<Value>> {
        let (send, receive) = oneshot::channel();
        self.state().pending.insert(id, send);
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let ended = self.ended.clone();
        if ended.is_aborted() {
            self.state().pending.remove(&id);
        }
        Box::pin(async move {
            let lost = || ended.reason().unwrap_or_else(Error::cancelled);
            receive.await.unwrap_or_else(|_| Err(lost()))
        })
    }

    /// Asks for a value. When `signal` stops, the helper hears of it and its answer is still
    /// awaited, so nothing goes on there once this has ended.
    pub fn request(
        self: &Arc<Self>,
        id: u64,
        method: &str,
        params: Value,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<Value>> {
        if let Err(reason) = signal.check() {
            return Box::pin(std::future::ready(Err(reason)));
        }
        let mut answer = self.ask(id, method, params);
        let (peer, signal) = (Arc::clone(self), signal.clone());
        Box::pin(async move {
            let result = tokio::select! {
                biased;
                result = &mut answer => result?,
                reason = signal.cancelled() => {
                    peer.cancel_own(id, &reason);
                    answer.await.map_err(|_| reason)?
                }
            };
            Ok(value_of(result))
        })
    }

    /// Tells the helper that a request of the core is no longer wanted.
    pub fn cancel_own(&self, id: u64, reason: &Error) {
        self.notify("cancel", json!({ "id": id, "reason": reason.message }));
    }

    /// Ends the input of the process, which asks it to exit.
    pub fn hang_up(&self) {
        locked(&self.lines).take();
    }

    /// The process is gone: whatever waits for it fails with `reason`.
    pub fn end(&self, reason: Error) {
        self.ended.abort(reason.clone());
        let state = std::mem::take(&mut *self.state());
        for served in state.served.into_values() {
            served.signal.abort(reason.clone());
        }
    }

    /// Takes one line of the process. Lines that are no message are output of its code.
    pub fn receive(self: &Arc<Self>, line: &str) {
        let Ok(message) = crate::json::from_str::<Incoming>(line) else {
            return;
        };
        match (message.id, message.method.as_deref()) {
            (Some(id), None) => {
                let answer = match message.error {
                    Some(failure) => Err(self.error(failure)),
                    None => Ok(message.result),
                };
                let waiting = self.state().pending.remove(&id);
                if let Some(waiting) = waiting {
                    let _ = waiting.send(answer);
                }
            }
            (Some(id), Some("stream.next")) => self.advance(id, &message.params),
            (Some(id), Some(method)) => self.serve(id, method.to_owned(), message.params),
            (None, Some("cancel")) => self.cancel(&message.params),
            (None, Some("stream.return")) => {
                let served =
                    number(&message.params, "id").and_then(|id| self.state().served.remove(&id));
                drop(served);
            }
            (None, Some("stop")) => {
                let served = number(&message.params, "id");
                let state = self.state();
                if let Some(served) = served.and_then(|id| state.served.get(&id)) {
                    served.stop.cancel();
                }
            }
            (None, Some(method)) => {
                if let Some(service) = self.service() {
                    service.notified(method, message.params);
                }
            }
            (None, None) => {}
        }
    }

    fn serve(self: &Arc<Self>, id: u64, method: String, params: Value) {
        let Some(service) = self.service() else {
            return self.respond(id, Err(Error::cancelled()));
        };
        let served = Served {
            signal: Abort::new(),
            stop: Abort::new(),
            parent: number(&params, "call"),
            stream: None,
        };
        let request = Request {
            id,
            method,
            params,
            signal: served.signal.clone(),
            stop: served.stop.clone(),
        };
        self.state().served.insert(id, served);
        let peer = Arc::clone(self);
        let work = async move {
            let signal = request.signal.clone();
            let answer = match abortable(service.answer(request), &signal).await {
                Ok(Answer::Stream(stream)) => {
                    let mut state = peer.state();
                    if let Some(served) = state.served.get_mut(&id) {
                        served.stream = Some(Arc::new(tokio::sync::Mutex::new(stream)));
                    }
                    Ok(json!({ "stream": true }))
                }
                Ok(Answer::Value(value)) => Ok(json!({ "value": value })),
                Err(error) => Err(error),
            };
            if !matches!(&answer, Ok(result) if result.get("stream").is_some()) {
                peer.state().served.remove(&id);
            }
            peer.respond(id, answer);
        };
        task::spawn("helper request", Box::pin(work));
    }

    /// Gives the helper the next item of a stream.
    fn advance(self: &Arc<Self>, id: u64, params: &Value) {
        let source = number(params, "id").unwrap_or_default();
        let found = self
            .state()
            .served
            .get(&source)
            .and_then(|served| Some((served.stream.clone()?, served.signal.clone())));
        let peer = Arc::clone(self);
        let work = async move {
            let item = match found {
                Some((stream, signal)) => {
                    let next = async move { stream.lock().await.next().await.transpose() };
                    abortable(Box::pin(next), &signal).await
                }
                None => Ok(None),
            };
            if !matches!(item, Ok(Some(_))) {
                let ended = peer.state().served.remove(&source);
                drop(ended);
            }
            peer.respond(
                id,
                item.map(|item| match item {
                    Some(value) => json!({ "value": value }),
                    None => json!({ "done": true }),
                }),
            );
        };
        task::spawn("helper stream", Box::pin(work));
    }

    fn respond(&self, id: u64, answer: Result<Value>) {
        self.write(&match answer {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => {
                let (message, code) = (error.message.clone(), error.code);
                let data = json!({ "code": code, "ref": self.keep(error) });
                let error = json!({ "code": -32000, "message": message, "data": data });
                json!({ "jsonrpc": "2.0", "id": id, "error": error })
            }
        });
    }

    fn keep(&self, error: Error) -> u64 {
        let id = self.next_id();
        let mut state = self.state();
        state.errors.push_back((id, error));
        if state.errors.len() > KEPT_ERRORS {
            state.errors.pop_front();
        }
        id
    }

    fn error(&self, failure: Failure) -> Error {
        let id = number(&failure.data, "ref");
        let state = self.state();
        let mut kept = state.errors.iter();
        kept.find(|(kept, _)| Some(*kept) == id).map_or_else(
            || Error::new(self.failed, failure.message),
            |(_, error)| error.clone(),
        )
    }

    /// A request inside a call that was stopped ends for the reason of that call.
    fn cancel(&self, params: &Value) {
        let state = self.state();
        let Some(served) = number(params, "id").and_then(|id| state.served.get(&id)) else {
            return;
        };
        let (signal, parent) = (served.signal.clone(), served.parent);
        drop(state);
        let service = self.service();
        let reason = parent.and_then(|call| service?.stopped(call));
        signal.abort(reason.unwrap_or_else(|| {
            let text = params.get("reason").and_then(Value::as_str);
            let text = text.filter(|text| !text.is_empty()).unwrap_or("cancelled");
            Error::new(codes::CANCELLED, text)
        }));
    }

    /// Drops the streams that the helper left open during a request of the core that ended.
    pub fn forget(&self, id: u64) {
        let mut state = self.state();
        let streams = state
            .served
            .iter()
            .filter(|(_, served)| served.parent == Some(id) && served.stream.is_some());
        let ids: Vec<u64> = streams.map(|(id, _)| *id).collect();
        let left: Vec<_> = ids.iter().map(|id| state.served.remove(id)).collect();
        drop(state);
        drop(left);
    }

    fn write(&self, message: &Value) {
        if let Some(lines) = &*locked(&self.lines) {
            let _ = lines.send(format!("{message}\n"));
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.state)
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The value in a result that is no stream.
pub fn value_of(mut result: Value) -> Value {
    result.get_mut("value").map(Value::take).unwrap_or_default()
}

pub fn number(params: &Value, key: &str) -> Option<u64> {
    params.get(key).and_then(Value::as_u64)
}
