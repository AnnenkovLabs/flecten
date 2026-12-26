//! The recent exchange of each chat, so "go ahead" still says what the work is about.

use std::collections::VecDeque;

use fl_base::{strings, utf16};
use fl_events::Event;
use fl_events::event::EventKind;
use indexmap::IndexMap;

use crate::scout::{ConversationEntry, Speaker};

const MAX_CONVERSATIONS: usize = 128;
const MAX_ENTRIES: usize = 8;
const MAX_ENTRY_CHARS: usize = 2000;

fn cut(text: &str) -> String {
    utf16::head(strings::trim(text), MAX_ENTRY_CHARS).to_owned()
}

fn entry_of(event: &Event) -> Option<(Speaker, &str)> {
    match &event.kind {
        EventKind::SessionStarted(started) if started.internal != Some(true) => {
            Some((Speaker::User, &started.prompt))
        }
        EventKind::SteerApplied(steer) => Some((Speaker::User, &steer.text)),
        EventKind::MessageFinished(message) => Some((
            Speaker::Assistant,
            message.summary.as_ref().unwrap_or(&message.text),
        )),
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct Conversations(IndexMap<String, VecDeque<ConversationEntry>>);

impl Conversations {
    /// Remembers a message of a chat that was read; another one is read from disk when needed.
    pub fn add(&mut self, id: &str, role: Speaker, text: &str) {
        let text = cut(text);
        let Some(entries) = self.0.get_mut(id).filter(|_| !text.is_empty()) else {
            return;
        };
        entries.push_back(ConversationEntry { role, text });
        if entries.len() > MAX_ENTRIES {
            entries.pop_front();
        }
    }

    pub fn forget(&mut self, id: &str) {
        self.0.shift_remove(id);
    }

    pub fn known(&self, id: &str) -> Option<Vec<ConversationEntry>> {
        self.0
            .get(id)
            .map(|entries| entries.iter().cloned().collect())
    }

    /// Takes in the log of a chat seen for the first time, which may already end with `message`,
    /// and returns the entries before it.
    pub fn load(
        &mut self,
        id: &str,
        events: &[Event],
        message: Option<&str>,
    ) -> Vec<ConversationEntry> {
        let current = message.map(cut);
        let mut entries: Vec<ConversationEntry> = events
            .iter()
            .filter_map(entry_of)
            .map(|(role, text)| ConversationEntry {
                role,
                text: cut(text),
            })
            .filter(|entry| !entry.text.is_empty())
            .collect();
        let last = entries.iter().rposition(|e| e.role == Speaker::User);
        if let (Some(current), Some(last)) = (&current, last)
            && entries[last].text == *current
        {
            entries.truncate(last);
        }
        entries.drain(..entries.len().saturating_sub(MAX_ENTRIES));
        let mut kept: VecDeque<_> = entries.iter().cloned().collect();
        if let Some(text) = current.filter(|text| !text.is_empty()) {
            kept.push_back(ConversationEntry {
                role: Speaker::User,
                text,
            });
        }
        self.0.insert(id.to_owned(), kept);
        while self.0.len() > MAX_CONVERSATIONS {
            self.0.shift_remove_index(0);
        }
        entries
    }
}
