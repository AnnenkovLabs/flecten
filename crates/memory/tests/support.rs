use std::sync::{Arc, Mutex};

use fl_base::{BoxFuture, Error, Result};
use fl_events::memory::{
    MemoryReconciliation, MemoryReconciliationResult, MemoryRecord, MemoryWrite,
};
use fl_events::{AssistantMessage, Message, ToolCall, ToolMessage, UserMessage};
use fl_memory::{History, MemoryRuntime, MemoryRuntimeOptions};
use fl_ports::MemoryPort;
use serde_json::{Value, json};

#[derive(Default)]
pub struct Port {
    pub records: Mutex<Vec<MemoryRecord>>,
    pub broken: Mutex<bool>,
}

pub fn record(id: &str, extra: Value) -> MemoryRecord {
    let mut value = json!({
        "id": id, "key": format!("k/{id}"), "kind": "context", "summary": format!("about {id}"),
        "content": format!("body of {id}"), "reason": "r", "cues": [], "priority": "normal",
        "sources": [{"sessionId": "old", "role": "user", "quote": "q",
            "digest": "a".repeat(64), "reference": "user:0"}],
        "revision": 1, "status": "active",
        "createdAt": "2026-12-01T10:00:00.000Z", "updatedAt": "2026-12-01T10:00:00.000Z"
    });
    for (key, field) in extra.as_object().into_iter().flatten() {
        value[key] = field.clone();
    }
    serde_json::from_value(value).unwrap()
}

impl Port {
    fn save(&self, write: MemoryWrite) -> MemoryRecord {
        let mut records = self.records.lock().unwrap();
        let mut value = serde_json::to_value(&write).unwrap();
        value.as_object_mut().unwrap().remove("expectedRevision");
        let saved = record(&format!("m{}", records.len() + 1), value);
        records.push(saved.clone());
        saved
    }
}

impl MemoryPort for Port {
    fn list(&self) -> BoxFuture<'_, Result<Vec<MemoryRecord>>> {
        let records = self.records.lock().unwrap().clone();
        let broken = *self.broken.lock().unwrap();
        Box::pin(async move {
            if broken {
                Err(Error::invalid("disk gone"))
            } else {
                Ok(records)
            }
        })
    }

    fn put(&self, write: MemoryWrite) -> BoxFuture<'_, Result<MemoryRecord>> {
        let saved = self.save(write);
        Box::pin(async { Ok(saved) })
    }

    fn forget<'a>(&'a self, id: &'a str, _: u64) -> BoxFuture<'a, Result<MemoryRecord>> {
        let found = record(id, json!({"status": "forgotten", "revision": 2}));
        Box::pin(async { Ok(found) })
    }

    fn reconcile(
        &self,
        change: MemoryReconciliation,
    ) -> BoxFuture<'_, Result<MemoryReconciliationResult>> {
        let saved = change
            .save
            .into_iter()
            .map(|write| self.save(write))
            .collect();
        Box::pin(async {
            Ok(MemoryReconciliationResult {
                saved,
                forgotten: Vec::new(),
            })
        })
    }
}

pub fn history(messages: Vec<Message>) -> History {
    let messages = Arc::new(messages);
    Arc::new(move || messages.clone())
}

pub fn runtime(port: Arc<Port>, messages: Vec<Message>) -> MemoryRuntime {
    MemoryRuntime::new(MemoryRuntimeOptions {
        port,
        automatic_read: None,
        automatic_write: None,
        session_id: "s1".to_owned(),
        system: "Project instructions.".to_owned(),
        messages: history(messages),
        secrets: vec!["hunter2-secret".to_owned()],
    })
}

pub fn human(text: &str) -> Message {
    Message::User(Box::new(UserMessage {
        content: text.to_owned(),
        memory_source: Some(text.to_owned()),
        ..UserMessage::default()
    }))
}

pub fn calls(list: &[(&str, &str, Value)]) -> Message {
    Message::Assistant(AssistantMessage {
        tool_calls: list
            .iter()
            .map(|(id, name, args)| ToolCall {
                id: (*id).to_owned(),
                name: (*name).to_owned(),
                args: args.clone(),
                extra_content: None,
            })
            .collect(),
        ..AssistantMessage::default()
    })
}

pub fn result(id: &str, name: &str, content: &str) -> Message {
    Message::Tool(ToolMessage {
        tool_call_id: id.to_owned(),
        name: name.to_owned(),
        content: content.to_owned(),
        ..ToolMessage::default()
    })
}
