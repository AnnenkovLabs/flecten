//! What the window hears without asking.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fl_base::{memory, task};
use fl_events::EventKind;
use fl_ports::{StampedEvent, Subscription};
use fl_proto_services::atlas::LocalAtlasSpace;
use serde::Serialize;
use serde_json::{Value, json};

use super::output::Output;
use crate::service::AppService;

const REST_AFTER: Duration = Duration::from_secs(1);

impl Output {
    fn broadcast_of(&self, message: impl Serialize) {
        if let Ok(message) = serde_json::to_value(message) {
            self.broadcast(&message);
        }
    }

    /// Sends an event of a chat. The pool took the keys out of it.
    fn event(&self, event: &StampedEvent) {
        if matches!(event.event.kind, EventKind::Error(_)) {
            return self.broadcast_of(event);
        }
        let Ok(line) = serde_json::to_string(event) else {
            return;
        };
        self.write_line(&line);
        if let Some(broker) = self.broker().filter(|broker| broker.client_count() > 0) {
            broker.broadcast_line(&line);
        }
    }
}

/// A line answers with whole messages, so its steps stay inside.
fn is_step(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::MessageDelta { .. }
            | EventKind::ReasoningDelta { .. }
            | EventKind::MessageStarted
            | EventKind::ToolCallProgress { .. }
    )
}

/// Once for all chats that end together, after what they held is gone.
async fn rest(resting: Arc<AtomicBool>) {
    tokio::time::sleep(REST_AFTER).await;
    resting.store(false, Ordering::SeqCst);
    memory::give_back();
}

fn watch_pages(app: &AppService, output: &Arc<Output>) {
    let home = app.lines.as_ref().map(|home| home.runtime.clone());
    let output = output.clone();
    app.atlas.watch(Arc::new(move |space, paths: Vec<String>| {
        if let Some(home) = home.as_ref().filter(|_| space == LocalAtlasSpace::Personal) {
            for path in &paths {
                for line in home.lines() {
                    let path = path.clone();
                    let read = async move { line.memory.changed(&path, false).await };
                    home.background(Box::pin(read));
                }
            }
        }
        output.broadcast(&json!({ "type": "atlas.changed", "space": space, "paths": paths }));
    }));
}

/// Sends every change of the app to its windows for as long as the result lives.
pub(super) fn follow(app: &AppService, output: &Arc<Output>) -> Vec<Subscription> {
    watch_pages(app, output);
    let mut subscriptions = Vec::new();
    let is_lines = app.lines.is_some();
    let to = output.clone();
    subscriptions.push(app.pool.subscribe_stamped(Arc::new(move |event| {
        if !(is_lines && is_step(&event.event.kind)) {
            to.event(event);
        }
    })));
    let to = output.clone();
    subscriptions.push(app.chatgpt.subscribe(Arc::new(move |state| {
        to.broadcast(&json!({ "type": "chatgpt.changed", "state": state }));
    })));
    let to = output.clone();
    subscriptions.push(app.terminal().subscribe(Arc::new(move |event| {
        to.broadcast(&json!({ "type": "terminal.event", "event": event }));
    })));
    let resting = Arc::new(AtomicBool::new(false));
    subscriptions.push(app.pool.subscribe_stamped(Arc::new(move |event| {
        if matches!(event.event.kind, EventKind::SessionFinished { .. })
            && !resting.swap(true, Ordering::SeqCst)
        {
            task::spawn("memory", Box::pin(rest(resting.clone())));
        }
    })));
    if let Some(source) = &app.source {
        let to = output.clone();
        subscriptions.push(
            source
                .git
                .subscribe(Arc::new(move |event| to.broadcast_of(event))),
        );
        let to = output.clone();
        subscriptions.push(
            source
                .pulls
                .subscribe(Arc::new(move |event| to.broadcast_of(event))),
        );
    }
    subscriptions
}

/// A message about the state of Lines.
pub(super) fn lines_changed(state: Value) -> Value {
    json!({ "type": "lines.changed", "state": state })
}

/// A notice of a line for the person.
pub(super) fn lines_push(id: &str, name: &str, text: &str, approval: bool) -> Value {
    let kind = if approval { "approval" } else { "message" };
    json!({ "type": "lines.push", "lineId": id, "name": name, "text": text, "kind": kind })
}
