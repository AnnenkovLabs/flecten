//! Keeps the start of the requests of a chat the same from run to run, so the provider finds it in
//! its cache.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use fl_agent_context::ChatHistory;
use fl_base::hash::sha256;
use fl_ports::{LIVE_TEXT_TOOLS, ToolRegistry};

/// What a chat offered so far.
#[derive(Default)]
pub(crate) struct StableTools(Mutex<State>);

#[derive(Default)]
struct State {
    /// Session the rest belongs to.
    session_id: String,
    /// Texts of the tools that list what is connected, as each model first read them.
    texts: HashMap<String, BTreeMap<String, String>>,
    /// The digest of what the last run offered.
    offered: Option<[u8; 32]>,
}

impl StableTools {
    /// The tools with the texts the chat already sent: a new list would cost the cached start, and
    /// some models refuse the thinking that came before it. What came or went is told in a message.
    pub fn keep(
        &self,
        tools: Arc<dyn ToolRegistry>,
        session_id: &str,
        history: &ChatHistory,
        model: &str,
    ) -> Arc<dyn ToolRegistry> {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if state.session_id != session_id {
            *state = State {
                session_id: session_id.to_owned(),
                ..State::default()
            };
        }
        let texts = state.texts.entry(model.to_owned()).or_default();
        for name in LIVE_TEXT_TOOLS {
            if let Some(tool) = tools.get(name) {
                texts
                    .entry(name.to_owned())
                    .or_insert_with(|| tool.spec().description.clone());
            }
        }
        let tools = tools.keep_texts(texts);
        // A run may offer other tools than the one before, as after a click in a summary. That is a
        // new start on purpose.
        let specs = serde_json::to_vec(&tools.static_specs()).unwrap_or_default();
        let offered = Some(sha256(&specs));
        if state.offered != offered {
            history.reset_prefix();
            state.offered = offered;
        }
        tools
    }

    /// After a compaction between runs nothing depends on the old texts.
    pub fn forget_texts(&self) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.texts.clear();
    }
}
