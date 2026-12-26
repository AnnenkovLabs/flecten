//! One process that is attached to the broker.

use std::sync::Arc;

use fl_base::hash::{hex, random_bytes};
use fl_base::{json, redact};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

use super::ipc::Outgoing;

/// An attached process. What it is sent waits for it in memory.
#[derive(Clone)]
pub struct BrokerClient {
    id: Arc<str>,
    queue: UnboundedSender<Outgoing>,
}

impl BrokerClient {
    pub(super) fn new(queue: UnboundedSender<Outgoing>) -> Self {
        Self {
            id: hex(&random_bytes::<8>()).into(),
            queue,
        }
    }

    /// Sixteen hex digits, different for each connection.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Sends a message to this process alone. One that is gone gets nothing.
    pub fn send(&self, message: &Value) {
        self.send_line(message_line(message));
    }

    pub(super) fn send_line(&self, line: Arc<str>) {
        let _ = self.queue.send(Outgoing::Line(line));
    }

    /// Ends the connection after what was sent so far.
    pub fn close(&self) {
        let _ = self.queue.send(Outgoing::End);
    }
}

/// The line of a message. The text of an error may quote a command, so keys are masked in it.
pub(super) fn message_line(message: &Value) -> Arc<str> {
    let mut line = match &message["message"] {
        Value::String(text) if message["type"] == "error" => {
            let mut safe = message.clone();
            safe["message"] = redact::redact(text).into();
            json::stringify(&safe)
        }
        _ => json::stringify(message),
    };
    line.push('\n');
    line.into()
}
