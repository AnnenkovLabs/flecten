//! What arrives over the workspace socket.

use super::*;

impl ComputerRuntime {
    pub(super) fn receive(&self, data: &str) {
        let Ok(Value::Object(mut frame)) = serde_json::from_str(data) else {
            return;
        };
        let cursor = match frame.get("cursor") {
            None => None,
            Some(cursor) => match cursor.as_u64() {
                Some(cursor) => Some(cursor),
                None => return,
            },
        };
        let Some(Value::Object(message)) = frame.remove("message") else {
            return;
        };
        let Some(kind) = message.get("type").and_then(Value::as_str) else {
            return;
        };
        if !self.stop.is_aborted() {
            let kind = kind.to_owned();
            self.message(&kind, cursor, message);
        }
    }

    pub(super) fn message(&self, kind: &str, cursor: Option<u64>, mut message: JsonObject) {
        if kind == "stream.hello" {
            // What was missed is gone, so a new runtime has to load the state again.
            if message.get("resumed") != Some(&Value::Bool(true)) {
                return self.finish(None, Some("link"));
            }
            let mut state = lock(&self.state);
            if !state.greeted {
                state.write(r#"{"type":"hello"}"#);
                state.greeted = true;
            }
            if state.sent.is_empty() {
                return state.flow();
            }
            // Answers given meanwhile come first; what is still open after them may never have
            // arrived.
            let id = fl_base::hash::uuid();
            let probe = json!({ "command": { "type": "computers.list", "requestId": id } });
            state.settling = Some(id);
            if let Some(socket) = &state.socket {
                socket.send(Outgoing::Text(probe.to_string()));
            }
            return;
        }
        {
            let mut state = lock(&self.state);
            if let (Some(cursor), Some(after)) = (cursor, state.after.as_mut()) {
                after.1 = cursor;
            }
            if PEER_ONLY.contains(&kind) {
                return;
            }
            if kind == "response"
                && let Some(id) = message.get("requestId").and_then(Value::as_str)
            {
                if state.settling.as_deref() == Some(id) {
                    if let Some(socket) = &state.socket {
                        for (_, line) in &state.sent {
                            let again = format!("{{\"command\":{line},\"again\":true}}");
                            socket.send(Outgoing::Text(again));
                        }
                    }
                    return state.flow();
                }
                state.sent.retain(|(known, _)| known != id);
            }
        }
        if kind == "status" {
            message.insert("location".into(), self.connection.id.clone().into());
        }
        self.handlers
            .line(&json::stringify(&Value::Object(message)));
    }
}
