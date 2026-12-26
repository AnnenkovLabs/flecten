//! What widgets tell the model, held until the person's next message.

use std::sync::{Mutex, PoisonError};

use fl_base::{prompt, utf16};
use fl_events::context_reference::{ContextKind, ContextReference};
use indexmap::IndexMap;

const MAX_SESSIONS: usize = 32;
const MAX_WIDGETS: usize = 8;
const MAX_TEXT: usize = 8000;

/// By widget call id: the server and its text.
type Widgets = IndexMap<String, (String, String)>;

/// The last text of every widget of the recent sessions.
#[derive(Default)]
pub struct McpAppContexts(Mutex<IndexMap<String, Widgets>>);

impl McpAppContexts {
    /// Each call replaces the last text of its widget; empty text removes it.
    pub fn set(&self, session_id: &str, call_id: &str, server: &str, text: &str) {
        let mut sessions = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut widgets = sessions.shift_remove(session_id).unwrap_or_default();
        widgets.shift_remove(call_id);
        if !text.is_empty() {
            let value = (server.to_owned(), utf16::head(text, MAX_TEXT).to_owned());
            widgets.insert(call_id.to_owned(), value);
        }
        if widgets.len() > MAX_WIDGETS {
            widgets.shift_remove_index(0);
        }
        if !widgets.is_empty() {
            sessions.insert(session_id.to_owned(), widgets);
        }
        if sessions.len() > MAX_SESSIONS {
            sessions.shift_remove_index(0);
        }
    }

    /// The texts of a session, which are then forgotten.
    pub fn take(&self, session_id: &str) -> Vec<ContextReference> {
        let widgets = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .shift_remove(session_id);
        let notice = prompt!("mcp-app-context.md", trim);
        widgets
            .unwrap_or_default()
            .into_values()
            .map(|(server, text)| ContextReference {
                kind: ContextKind::McpApp,
                label: format!("Widget of {server}"),
                source: server,
                text: format!("{notice}\n\n{text}"),
            })
            .collect()
    }
}
