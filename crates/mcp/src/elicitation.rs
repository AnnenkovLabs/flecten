//! Questions of servers to the person, kept until someone answers them.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_ports::Subscription;
use indexmap::IndexMap;
use serde_json::Value;
use tokio::sync::oneshot;

use crate::problem::MCP_FAILED;
use crate::question::{
    Asked, McpElicitationAction, McpElicitationMode, McpElicitationRequest, McpElicitationResponse,
};
use crate::schema;

/// How long a server waits for a person, separate from the timeout of its requests.
pub(crate) const ELICITATION_WAIT: Duration = Duration::from_secs(600);
const MAX_PENDING: usize = 16;

/// Gets every question that is open now.
pub type OnElicitations = Arc<dyn Fn(&[McpElicitationRequest]) + Send + Sync>;

struct Pending {
    request: McpElicitationRequest,
    answer: oneshot::Sender<McpElicitationResponse>,
}

#[derive(Default)]
struct State {
    pending: IndexMap<String, Pending>,
    listeners: BTreeMap<u64, OnElicitations>,
    last_question: u64,
    last_listener: u64,
    closed: bool,
}

/// The open questions of all servers. Cloning gives another handle to the same questions.
#[derive(Clone, Default)]
pub struct McpElicitationBroker(Arc<Mutex<State>>);

/// Takes a question back when nobody waits for its answer any more.
struct Asking {
    broker: McpElicitationBroker,
    id: String,
}

impl Drop for Asking {
    fn drop(&mut self) {
        let taken = self.broker.lock().pending.shift_remove(&self.id);
        if taken.is_some() {
            self.broker.emit();
        }
    }
}

impl McpElicitationBroker {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn emit(&self) {
        let listeners: Vec<_> = self.lock().listeners.values().cloned().collect();
        for listener in listeners {
            // Read for each call, so a change on another thread is not covered by an older list.
            listener(&self.pending());
        }
    }

    /// The open questions, oldest first.
    pub fn pending(&self) -> Vec<McpElicitationRequest> {
        self.lock()
            .pending
            .values()
            .map(|entry| entry.request.clone())
            .collect()
    }

    pub(crate) fn asks(&self, server: &str) -> bool {
        self.lock()
            .pending
            .values()
            .any(|entry| entry.request.server == server)
    }

    /// Calls `listener` whenever a question comes or goes, until the handle is dropped.
    pub fn on_change(&self, listener: OnElicitations) -> Subscription {
        let mut state = self.lock();
        state.last_listener += 1;
        let id = state.last_listener;
        state.listeners.insert(id, listener);
        let broker = self.clone();
        Subscription::new(Box::new(move || {
            // Dropped after the lock: it may own the last handle to something that asks here.
            let listener = broker.lock().listeners.remove(&id);
            drop(listener);
        }))
    }

    /// Asks the person to sign in to a server; `message` is the title of the tool that waits.
    pub(crate) fn sign_in(
        &self,
        server: &str,
        message: &str,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<McpElicitationResponse>> {
        let asked = Asked {
            mode: Some(McpElicitationMode::SignIn),
            message: message.to_owned(),
            requested_schema: None,
            url: None,
            elicitation_id: None,
        };
        self.ask(server, asked, signal)
    }

    /// Asks what a server sent as `params` of `elicitation/create`. The question is open when this
    /// returns; an abort answers it with `cancel`.
    pub fn request(
        &self,
        server: &str,
        params: Value,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<McpElicitationResponse>> {
        match Asked::parse(params) {
            Ok(asked) => self.ask(server, asked, signal),
            Err(issue) => {
                let text = format!("MCP elicitation request is invalid: {issue}");
                Box::pin(async { Err(Error::invalid(text)) })
            }
        }
    }

    fn ask(
        &self,
        server: &str,
        asked: Asked,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<McpElicitationResponse>> {
        let cancel = || McpElicitationResponse::new(McpElicitationAction::Cancel);
        let mut state = self.lock();
        if state.closed {
            return Box::pin(async { Err(Error::new(MCP_FAILED, "MCP elicitation is closed")) });
        }
        if state.pending.len() >= MAX_PENDING {
            let text = format!("MCP elicitation already has {MAX_PENDING} pending requests");
            return Box::pin(async { Err(Error::new(MCP_FAILED, text)) });
        }
        if signal.is_aborted() {
            return Box::pin(async move { Ok(cancel()) });
        }
        state.last_question += 1;
        let id = format!("elicit_{}", state.last_question);
        let request = McpElicitationRequest {
            id: id.clone(),
            created_at: now_ms(),
            server: server.to_owned(),
            mode: asked.mode.unwrap_or(McpElicitationMode::Form),
            message: asked.message,
            requested_schema: asked.requested_schema,
            url: asked.url,
            elicitation_id: asked.elicitation_id,
        };
        let (answer, answered) = oneshot::channel();
        state
            .pending
            .insert(id.clone(), Pending { request, answer });
        drop(state);
        self.emit();
        let asking = Asking {
            broker: self.clone(),
            id,
        };
        let signal = signal.clone();
        Box::pin(async move {
            let _asking = asking;
            tokio::select! {
                answer = answered => Ok(answer.unwrap_or_else(|_| cancel())),
                _ = signal.cancelled() => Ok(cancel()),
            }
        })
    }

    /// Gives a server its answer; false when the question is no longer open.
    pub fn answer(&self, id: &str, response: Value) -> Result<bool> {
        let mode = self
            .lock()
            .pending
            .get(id)
            .map(|entry| (entry.request.mode, entry.request.requested_schema.clone()));
        let Some((mode, form)) = mode else {
            return Ok(false);
        };
        let response = McpElicitationResponse::parse(response).map_err(|issue| {
            Error::invalid(format!("MCP elicitation response is invalid: {issue}"))
        })?;
        if response.action == McpElicitationAction::Accept
            && mode == McpElicitationMode::Form
            && let Some(form) = form
        {
            let content = Value::Object(response.content.clone().unwrap_or_default());
            let wrong = match schema::compile(&form) {
                Ok(form) => schema::mismatch(&form, &content),
                Err(error) => Some(error.message),
            };
            if let Some(wrong) = wrong {
                let text =
                    format!("MCP form response does not match the requested fields: {wrong}");
                return Err(Error::invalid(text));
            }
        }
        Ok(self.resolve(id, response))
    }

    fn resolve(&self, id: &str, response: McpElicitationResponse) -> bool {
        let taken = self.lock().pending.shift_remove(id);
        let Some(entry) = taken else { return false };
        // The asker may have gone meanwhile.
        let _ = entry.answer.send(response);
        self.emit();
        true
    }

    /// Answers `cancel`; false when the question is no longer open.
    pub fn cancel(&self, id: &str) -> bool {
        self.resolve(
            id,
            McpElicitationResponse::new(McpElicitationAction::Cancel),
        )
    }

    /// Cancels every question of a server and gives their number.
    pub fn cancel_server(&self, server: &str) -> usize {
        let ids: Vec<String> = self
            .pending()
            .into_iter()
            .filter(|request| request.server == server)
            .map(|request| request.id)
            .collect();
        ids.iter().filter(|id| self.cancel(id)).count()
    }

    /// Cancels everything and takes no more questions.
    pub fn close(&self) {
        let mut state = self.lock();
        state.closed = true;
        let listeners = std::mem::take(&mut state.listeners);
        let pending = std::mem::take(&mut state.pending);
        drop(state);
        drop((listeners, pending));
    }
}
