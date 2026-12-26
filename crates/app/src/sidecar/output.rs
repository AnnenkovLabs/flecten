//! Where messages go: to the program that started this process and to those attached to it.

use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use fl_base::redact::redact;
use fl_base::{Error, codes};
use fl_ports::refusal_of;
use fl_session_host::{BrokerClient, SidecarBroker};
use serde_json::{Map, Value, json};

/// The output of this process, one JSON message on each line.
pub(crate) struct Output {
    // shortcut: a reader that stalls holds up whoever writes; give it a thread when that shows.
    local: Mutex<Box<dyn Write + Send>>,
    broker: OnceLock<Arc<SidecarBroker>>,
}

impl Output {
    pub fn new(local: Box<dyn Write + Send>) -> Arc<Self> {
        Arc::new(Self {
            local: Mutex::new(local),
            broker: OnceLock::new(),
        })
    }

    /// From now on broadcasts also go to the processes that attach.
    pub fn set_broker(&self, broker: Arc<SidecarBroker>) {
        let _ = self.broker.set(broker);
    }

    pub fn broker(&self) -> Option<&Arc<SidecarBroker>> {
        self.broker.get()
    }

    /// Writes a line that is complete already. Nobody is left to hear of a failure.
    pub fn write_line(&self, line: &str) {
        let mut local = self.local.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = local
            .write_all(line.as_bytes())
            .and_then(|()| local.write_all(b"\n"))
            .and_then(|()| local.flush());
    }

    /// Sends a message to the program that started this process.
    pub fn local(&self, message: &Value) {
        let text = message.get("message").and_then(Value::as_str);
        if let Some(text) = text.filter(|_| message["type"] == "error") {
            let mut safe = message.clone();
            safe["message"] = redact(text).into();
            self.write_line(&safe.to_string());
        } else {
            self.write_line(&message.to_string());
        }
    }

    /// Sends a message to every program that uses this workspace.
    pub fn broadcast(&self, message: &Value) {
        self.local(message);
        if let Some(broker) = self.broker() {
            broker.broadcast(message);
        }
    }
}

/// One program that uses the workspace.
#[derive(Clone)]
pub(crate) enum Sink {
    Local(Arc<Output>),
    Attached(BrokerClient),
}

/// `fields` as the response to a request, or as they are to a command that wants none.
fn response(request_id: Option<&str>, fields: Map<String, Value>) -> Value {
    let Some(id) = request_id else {
        return Value::Object(fields);
    };
    let mut message = json!({ "type": "response", "requestId": id });
    if let Value::Object(message) = &mut message {
        message.extend(fields);
    }
    message
}

/// The `code` of a message about input that makes no sense.
fn invalid(message: &str) -> Value {
    json!({ "type": "error", "code": "invalid_input", "message": message })
}

impl Sink {
    pub fn send(&self, message: &Value) {
        match self {
            Self::Local(output) => output.local(message),
            Self::Attached(client) => client.send(message),
        }
    }

    /// Answers a command that worked.
    pub fn respond(&self, request_id: Option<&str>, fields: Map<String, Value>) {
        let mut answer = Map::from_iter([("ok".to_owned(), true.into())]);
        answer.extend(fields);
        self.send(&response(request_id, answer));
    }

    /// Tells of input that is no command.
    pub fn refuse(&self, message: &str) {
        self.send(&invalid(message));
    }

    /// Answers a request with an error, or tells of it when nobody asked.
    pub fn reject(&self, request_id: Option<&str>, message: &str) {
        if request_id.is_none() {
            return self.refuse(message);
        }
        let error = json!({ "ok": false, "error": redact(message) });
        if let Value::Object(error) = error {
            self.send(&response(request_id, error));
        }
    }

    /// Answers a command that failed. Refusals carry a code that the client translates.
    pub fn fail(&self, request_id: Option<&str>, error: &Error) {
        let message = error.to_string();
        let Some(refusal) = refusal_of(error) else {
            return self.reject(request_id, &message);
        };
        // Atlas has no text of its own: its code is the message.
        let is_code = message == refusal.code;
        if request_id.is_none() {
            if is_code {
                let code = &refusal.code;
                self.send(&json!({ "type": "error", "code": code, "message": message }));
            } else {
                self.refuse(&message);
            }
            return;
        }
        let answer = json!({ "ok": false, "error": redact(&message), "code": refusal.code });
        if let Value::Object(mut answer) = answer {
            answer.extend(refusal.fields.clone());
            self.send(&response(request_id, answer));
        }
    }
}

/// The message about a start that failed.
pub(super) fn startup_failure(error: &Error) -> Value {
    let is_locked = error.code == codes::PROJECT_LOCKED;
    let code = if is_locked {
        "project_locked"
    } else {
        "startup_failed"
    };
    json!({ "type": "error", "code": code, "message": error.to_string() })
}

#[cfg(test)]
pub(super) mod testing {
    use super::*;

    /// Keeps what was written.
    #[derive(Clone, Default)]
    pub struct Written(Arc<Mutex<Vec<u8>>>);

    impl Write for Written {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .write(bytes)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Written {
        pub fn messages(&self) -> Vec<Value> {
            let bytes = std::mem::take(&mut *self.0.lock().unwrap());
            let text = String::from_utf8(bytes).unwrap();
            text.lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        }
    }
}
