use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fl_base::paths::session_paths;
use fl_base::{BoxFuture, Error, Result};
use fl_events::Event;
use fl_ports::{HarnessService, ServiceCall, ServiceNext, ServiceReply, Services, SessionLogs};
use fl_proto::modules::ModuleServiceView;
use fl_session_host::SessionStorage;
use serde_json::{Value, json};

pub fn event(value: Value) -> Event {
    Event::parse(value).unwrap()
}

pub fn started(id: &str, prompt: &str) -> Event {
    started_with(id, json!({ "prompt": prompt }))
}

pub fn started_with(id: &str, more: Value) -> Event {
    let mut value = json!({
        "type": "session.started", "sessionId": id, "provider": "p", "model": "m", "prompt": "go",
    });
    value
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    event(value)
}

pub fn result(id: &str, reason: &str) -> Value {
    json!({
        "sessionId": id,
        "pass": reason == "done",
        "stopReason": reason,
        "summary": "done",
        "turns": 1,
        "usage": { "input": 1, "output": 1, "cached": 0 },
    })
}

pub fn finished(id: &str) -> Event {
    ended(id, "done")
}

pub fn ended(id: &str, reason: &str) -> Event {
    event(json!({ "type": "session.finished", "sessionId": id, "result": result(id, reason) }))
}

pub fn delta(id: &str, text: &str) -> Event {
    event(json!({ "type": "message.delta", "sessionId": id, "text": text }))
}

pub fn answered(id: &str, text: &str) -> Event {
    event(json!({
        "type": "message.finished", "sessionId": id, "text": text, "reasoning": "", "toolCalls": [],
    }))
}

pub fn of_worker(id: &str, inner: &Event) -> Event {
    event(json!({ "type": "worker.event", "sessionId": id, "event": inner }))
}

/// The harness without modules. With `wrapped` a module stands in front of the storage and passes
/// every request on.
#[derive(Default)]
pub struct Modules {
    pub wrapped: bool,
    pub asked: AtomicUsize,
}

impl Services for Modules {
    fn has(&self, id: &str) -> bool {
        self.wrapped && id == HarnessService::Storage.as_str()
    }

    fn inspect(&self) -> Vec<ModuleServiceView> {
        Vec::new()
    }

    fn validate(&self, _defaults: &[HarnessService]) -> Result<()> {
        Ok(())
    }

    fn invoke(
        &self,
        call: ServiceCall,
        fallback: Option<ServiceNext>,
    ) -> BoxFuture<'static, Result<ServiceReply>> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        match fallback {
            Some(next) => next(call),
            None => Box::pin(async { Err(Error::internal("No service")) }),
        }
    }
}

pub fn storage(cwd: &Path) -> Arc<SessionStorage> {
    storage_with(cwd, Arc::default(), Vec::new())
}

pub fn storage_with(
    cwd: &Path,
    modules: Arc<Modules>,
    secrets: Vec<String>,
) -> Arc<SessionStorage> {
    Arc::new(SessionStorage::new(
        cwd.to_owned(),
        Arc::new(move || secrets.clone()),
        Arc::new(move || Arc::clone(&modules) as Arc<dyn Services>),
        Arc::new(|| Box::pin(async { Ok(()) })),
    ))
}

/// Writes events into their journals and waits until the list of sessions has them.
pub async fn record(storage: &SessionStorage, events: impl IntoIterator<Item = Event>) {
    for event in events {
        storage.persist(event).await.unwrap();
    }
    storage.indexed().await.unwrap();
}

/// Types of the events in a journal, those of a Worker with `worker.` before them.
pub fn journal_types(cwd: &Path, id: &str) -> Vec<String> {
    let text = fs::read_to_string(session_paths(cwd, id).unwrap().events).unwrap();
    let lines = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    lines
        .map(|line| match &line["event"]["event"]["type"] {
            Value::String(inner) => format!("worker.{inner}"),
            _ => line["event"]["type"].as_str().unwrap().to_owned(),
        })
        .collect()
}

pub fn put(path: &Path, content: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// Waits until something is so.
pub async fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    for _ in 0..500 {
        if is_so() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("never: {what}");
}
