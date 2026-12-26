//! Keeps the system prompt of an open chat while only its date or git state changed, so the
//! provider cache of the prefix still hits.

use std::collections::HashMap;
use std::sync::Arc;

use fl_base::hash::sha256;
use fl_events::event::RunRole;
use fl_events::{Event, EventKind};
use fl_ports::{LIVE_TEXT_TOOLS, ToolRegistry};

use crate::system_prompt::SystemPrompt;

/// The digest of the static text and the tools, which together take a hundred kilobytes.
type StaticKey = [u8; 32];

struct RolePrompt {
    prompt: Arc<SystemPrompt>,
    static_key: StaticKey,
}

/// The frozen prompts of the chats.
#[derive(Default)]
pub struct PromptStability {
    sessions: HashMap<String, Arc<SystemPrompt>>,
    roles: HashMap<(String, RunRole), RolePrompt>,
    last_static_key: Option<StaticKey>,
}

fn static_key(prompt: &SystemPrompt, tools: &dyn ToolRegistry, folder: &str) -> StaticKey {
    let text = if prompt.system_parts.is_empty() {
        prompt.system.to_string()
    } else {
        prompt
            .system_parts
            .iter()
            .filter(|part| !part.dynamic && !part.session_frozen)
            .map(|part| fl_base::strings::trim(&part.text))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    // An open chat keeps the live descriptions it started with, so they change nothing for it.
    let mut specs = tools.static_specs();
    for spec in &mut specs {
        if LIVE_TEXT_TOOLS.contains(&spec.name.as_str()) {
            spec.description.clear();
        }
    }
    let specs = serde_json::to_string(&specs).unwrap_or_default();
    sha256(format!("{folder}\0{text}\0{specs}").as_bytes())
}

impl PromptStability {
    /// Starts from the prompt and tools the workspace was opened with.
    pub fn new(initial: Option<(&SystemPrompt, &dyn ToolRegistry)>) -> Self {
        let mut stability = Self::default();
        if let Some((prompt, tools)) = initial {
            stability.seed(prompt, tools);
        }
        stability
    }

    /// Takes this prompt as the one a later refresh is compared with.
    pub fn seed(&mut self, prompt: &SystemPrompt, tools: &dyn ToolRegistry) {
        self.last_static_key = Some(static_key(prompt, tools, ""));
    }

    /// Freezes the prompt of a chat at its first run and lets it go when the history changes.
    pub fn note(&mut self, event: &Event, prompt: &Arc<SystemPrompt>) {
        let Some(id) = event.session() else { return };
        match event.kind {
            EventKind::SessionStarted(_) | EventKind::MessageFinished(_) => {
                if !self.sessions.contains_key(id) {
                    self.sessions.insert(id.to_owned(), prompt.clone());
                }
            }
            EventKind::HistoryEdited { .. } | EventKind::HistorySelected { .. } => self.forget(id),
            _ => {}
        }
    }

    pub fn forget(&mut self, session_id: &str) {
        self.sessions.remove(session_id);
        self.roles.retain(|(id, _), _| id != session_id);
    }

    /// The prompt of a Talker or Worker: the first one stays while its static text, its tools and
    /// its folder do. A chat that moved must not keep a prompt that names the old folder.
    pub fn stabilize_role(
        &mut self,
        session_id: Option<&str>,
        role: RunRole,
        next: Arc<SystemPrompt>,
        tools: &dyn ToolRegistry,
        force: bool,
        folder: &str,
    ) -> Arc<SystemPrompt> {
        let Some(id) = session_id else { return next };
        let key = static_key(&next, tools, folder);
        let slot = (id.to_owned(), role);
        if let Some(known) = self.roles.get(&slot)
            && !force
            && known.static_key == key
        {
            return known.prompt.clone();
        }
        let prompt = next.clone();
        self.roles.insert(
            slot,
            RolePrompt {
                prompt,
                static_key: key,
            },
        );
        next
    }

    /// Whether the chat keeps a frozen prompt, so the git and date block of a refresh is never read.
    pub fn frozen(&self, session_id: Option<&str>) -> bool {
        session_id.is_some_and(|id| self.sessions.contains_key(id))
    }

    pub fn current(
        &self,
        session_id: Option<&str>,
        fallback: Arc<SystemPrompt>,
    ) -> Arc<SystemPrompt> {
        session_id
            .and_then(|id| self.sessions.get(id))
            .cloned()
            .unwrap_or(fallback)
    }

    /// Whether the open chats have to take the refreshed prompt: the caller asked for it, or the
    /// static text or the tools changed.
    pub fn begin_refresh(
        &mut self,
        next: &SystemPrompt,
        tools: &dyn ToolRegistry,
        explicit: bool,
    ) -> bool {
        let key = static_key(next, tools, "");
        let last = self.last_static_key.replace(key);
        let changed = last.is_some_and(|last| last != key);
        explicit || changed
    }

    /// The prompt a refreshed chat goes on with.
    pub fn resolve(
        &mut self,
        session_id: Option<&str>,
        next: Arc<SystemPrompt>,
        force: bool,
    ) -> Arc<SystemPrompt> {
        let Some(frozen) = session_id.and_then(|id| self.sessions.get_mut(id)) else {
            return next;
        };
        if force {
            *frozen = next;
        }
        frozen.clone()
    }
}
