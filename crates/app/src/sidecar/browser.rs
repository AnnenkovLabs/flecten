//! What the window hears of the agent browser, and requests to the person as notifications.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use fl_base::{Abort, task};
use fl_browser::{BrowserEvent, OnBrowserEvent};
use fl_ports::CommandBus as _;
use fl_proto::agent_ui::AgentUiAction;
use serde::Deserialize;
use serde_json::{Value, json};

use super::output::Output;
use super::running::Sidecar;

const NOTIFY: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
struct Handoff {
    id: String,
    text: String,
    site: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asking {
    session_id: String,
    handoff: Handoff,
}

fn asking(event: &BrowserEvent) -> Option<Asking> {
    match event {
        BrowserEvent::State { state } if state.get("handoff").is_some_and(Value::is_object) => {
            Asking::deserialize(&**state).ok()
        }
        _ => None,
    }
}

/// Sends browser events to the window. A new request to the person also goes out like
/// `notify_user`, to the desktop and to paired phones.
pub(super) fn relay(output: Arc<Output>, opened: Arc<OnceLock<Weak<Sidecar>>>) -> OnBrowserEvent {
    let told = Mutex::new(HashSet::new());
    Arc::new(move |event| {
        output.broadcast(&json!({ "type": "browser.event", "event": event }));
        let Some(Asking {
            session_id,
            handoff,
        }) = asking(&event)
        else {
            return;
        };
        let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(sidecar) = opened.get().and_then(Weak::upgrade) else {
            return;
        };
        let Handoff { id, text, site } = handoff;
        if !told.insert(id) {
            return;
        }
        let message = if site.is_empty() {
            text.clone()
        } else {
            format!("{text} ({site})")
        };
        let action = AgentUiAction::Notify {
            title: text,
            message,
        };
        let host = sidecar.runtime.app.agent_host.clone();
        let sent = async move {
            // No window to show it is no failure: the card waits in the chat.
            drop(host.ui(&session_id, action, Abort::timeout(NOTIFY)).await);
        };
        task::spawn("browser request", Box::pin(sent));
    })
}
