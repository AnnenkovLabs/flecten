//! Passes the lines of a client through to the first process, and answers for it when it is gone.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{BoxFuture, task};
use indexmap::IndexSet;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::watch;

use super::MAX_IPC_LINE_BYTES;
use super::attach::{AttachedBroker, BrokerWriter};

/// Gets the id of a request, when it had one, and why it failed.
pub type RequestFailure = Box<dyn Fn(Option<&str>, &str) + Send + Sync>;

/// Where the answers go.
pub struct ForwarderOptions {
    /// Takes a line of the first process for the client.
    pub write_line: Box<dyn Fn(&str) + Send + Sync>,
    /// Tells the client that a request failed.
    pub on_request_error: RequestFailure,
}

/// The connection of a client to the first process. Every request gets an answer, also when the
/// first process ends before it gave one.
pub struct AttachedForwarder {
    shared: Arc<Shared>,
    outgoing: BrokerWriter,
    closed: watch::Receiver<bool>,
}

struct Shared {
    options: ForwarderOptions,
    pending: Mutex<Pending>,
}

#[derive(Default)]
struct Pending {
    ids: IndexSet<String>,
    /// The connection is over: nothing more will be answered.
    over: bool,
}

/// The fields that tell what a line is.
#[derive(Default, Deserialize)]
struct Head {
    #[serde(default, rename = "type")]
    kind: Value,
    #[serde(default, rename = "requestId")]
    request_id: Value,
}

impl Head {
    fn of(line: &str) -> Self {
        fl_base::json::from_str(line).unwrap_or_default()
    }
}

impl AttachedForwarder {
    /// Starts to pass on what the first process sends.
    pub fn start(mut broker: AttachedBroker, options: ForwarderOptions) -> Self {
        let shared = Arc::new(Shared {
            options,
            pending: Mutex::default(),
        });
        let (over, closed) = watch::channel(false);
        let outgoing = broker.outgoing.clone();
        let reading = Arc::clone(&shared);
        task::spawn(
            "attached lines",
            Box::pin(async move {
                while let Some(line) = broker.next_line().await {
                    let head = Head::of(&line);
                    if let Value::String(id) = &head.request_id
                        && head.kind == "response"
                    {
                        reading.lock().ids.shift_remove(id);
                    }
                    (reading.options.write_line)(&line);
                }
                reading.lock().over = true;
                reading
                    .reject_pending("Primary sidecar disconnected before completing the request");
                let _ = over.send(true);
            }),
        );
        Self {
            shared,
            outgoing,
            closed,
        }
    }

    /// Passes a line on, or answers it with an error.
    pub fn send(&self, line: &str) {
        let id = match Head::of(line).request_id {
            Value::String(id) => Some(id),
            _ => None,
        };
        let fail = |message| (self.shared.options.on_request_error)(id.as_deref(), message);
        if line.len() > MAX_IPC_LINE_BYTES {
            return fail("command exceeds 4 MiB");
        }
        let over = {
            let mut pending = self.shared.lock();
            if let Some(id) = id.as_ref().filter(|_| !pending.over) {
                pending.ids.insert(id.clone());
            }
            pending.over
        };
        if !over && self.outgoing.send_line(line) {
            return;
        }
        // A request that was already answered with the end of the connection needs no second one.
        let unanswered = over
            || id
                .as_ref()
                .is_none_or(|id| self.shared.lock().ids.shift_remove(id));
        if unanswered {
            fail("Primary sidecar disconnected before receiving the request");
        }
    }

    /// Answers every open request with this error.
    pub fn reject_pending(&self, reason: &str) {
        self.shared.reject_pending(reason);
    }

    /// Number of requests without an answer.
    pub fn pending_count(&self) -> usize {
        self.shared.lock().ids.len()
    }

    /// Resolves when the connection is over and every request has its answer.
    pub fn closed(&self) -> BoxFuture<'static, ()> {
        let mut closed = self.closed.clone();
        Box::pin(async move {
            let _ = closed.wait_for(|over| *over).await;
        })
    }

    /// Ends the connection after what was sent so far.
    pub fn close(&self) {
        self.outgoing.close();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn reject_pending(&self, reason: &str) {
        let ids = std::mem::take(&mut self.lock().ids);
        for id in &ids {
            (self.options.on_request_error)(Some(id), reason);
        }
    }
}
