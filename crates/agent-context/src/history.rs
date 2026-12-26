//! The conversation of a chat with what was measured about it.
//!
//! The session keeps one `ChatHistory` for a chat and every run works on it, so the marks live as
//! long as the messages they are about.

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::error::codes;
use fl_base::{Error, Result};
use fl_context::{
    PROFILE_4, assert_stable_prefix, estimate_messages, page_start_index, prefix_hash,
};
use fl_events::Message;
use fl_memory::History;

/// The cached start of the request: system prompt, tools and the pages before the current one.
struct Prefix {
    page_start: usize,
    hash: String,
}

/// How large the request was that ended with message `at_count`, as the provider counted it.
#[derive(Clone, Copy)]
struct ProviderTokens {
    tokens: u64,
    at_count: usize,
}

#[derive(Default)]
struct State {
    messages: Arc<Vec<Message>>,
    prefix: Option<Prefix>,
    provider_tokens: Option<ProviderTokens>,
    /// Tool results before this index were already cut to their share of the window.
    budgeted: usize,
}

/// The messages of a chat. Clones share them.
#[derive(Clone, Default)]
pub struct ChatHistory(Arc<Mutex<State>>);

/// The messages open for a change. Do not hold it over an `await`.
pub struct HistoryEdit<'a>(MutexGuard<'a, State>);

impl Deref for HistoryEdit<'_> {
    type Target = Vec<Message>;

    fn deref(&self) -> &Vec<Message> {
        &self.0.messages
    }
}

impl DerefMut for HistoryEdit<'_> {
    fn deref_mut(&mut self) -> &mut Vec<Message> {
        Arc::make_mut(&mut self.0.messages)
    }
}

impl Drop for HistoryEdit<'_> {
    fn drop(&mut self) {
        self.0.budgeted = self.0.budgeted.min(self.0.messages.len());
    }
}

impl ChatHistory {
    pub fn new(messages: Vec<Message>) -> Self {
        Self(Arc::new(Mutex::new(State {
            messages: Arc::new(messages),
            ..State::default()
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The messages as they are now; later changes do not reach the answer.
    pub fn messages(&self) -> Arc<Vec<Message>> {
        self.state().messages.clone()
    }

    /// Reads the messages of each moment, for memory and pages.
    pub fn reader(&self) -> History {
        let history = self.clone();
        Arc::new(move || history.messages())
    }

    pub fn len(&self) -> usize {
        self.state().messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn push(&self, message: Message) {
        self.edit().push(message);
    }

    /// Changes messages in place, adds or removes them at the end. For other messages use `replace`.
    pub fn edit(&self) -> HistoryEdit<'_> {
        HistoryEdit(self.state())
    }

    /// Puts another conversation in place of this one and forgets what was measured.
    pub fn replace(&self, messages: Vec<Message>) {
        *self.state() = State {
            messages: Arc::new(messages),
            ..State::default()
        };
    }

    /// `replace` by the shorter form of the same conversation: its tool results are measured.
    pub(crate) fn compacted(&self, messages: Vec<Message>) {
        self.replace(messages);
        self.mark_budgeted();
    }

    /// Tool results before this index have their share of the window.
    pub(crate) fn budgeted(&self) -> usize {
        self.state().budgeted
    }

    pub(crate) fn mark_budgeted(&self) {
        let mut state = self.state();
        state.budgeted = state.messages.len();
    }

    /// Keeps the size of a request as the provider counted it; it held the first `at_count` messages.
    pub fn record_provider_tokens(&self, tokens: u64, at_count: usize) {
        if tokens > 0 {
            self.state().provider_tokens = Some(ProviderTokens { tokens, at_count });
        }
    }

    /// The larger of an estimate by characters and the last count of the provider with what came
    /// after it.
    pub fn calibrated_estimate(&self, by_characters: u64) -> u64 {
        let state = self.state();
        let counted = state.provider_tokens.and_then(|known| {
            let tail = state.messages.get(known.at_count..)?;
            Some(known.tokens + estimate_messages(tail, PROFILE_4).tokens)
        });
        counted.map_or(by_characters, |counted| counted.max(by_characters))
    }

    /// Lets the next request have another system prompt or other tools.
    pub fn reset_prefix(&self) {
        self.state().prefix = None;
    }

    /// Fails when the cached start of the request changed inside a page: every request after that
    /// would pay for the whole conversation again.
    pub(crate) fn check_prefix(&self, system: &str, tools: &str) -> Result<()> {
        let messages = self.messages();
        let page_start = page_start_index(&messages);
        let pages = serde_json::to_string(&messages[..page_start])?;
        let key = format!("{system}\0{tools}");
        let mut state = self.state();
        match &state.prefix {
            Some(known) if known.page_start == page_start => {
                assert_stable_prefix(&known.hash, &key, &pages)
                    .map_err(|error| Error::new(codes::CONTEXT_OVERFLOW, error.message))
            }
            _ => {
                state.prefix = Some(Prefix {
                    page_start,
                    hash: prefix_hash(&key, &pages),
                });
                Ok(())
            }
        }
    }

    /// Takes the messages as a new start after the harness itself shortened them.
    pub(crate) fn restart_prefix(&self, system: &str, tools: &str) -> Result<()> {
        {
            let mut state = self.state();
            state.prefix = None;
            state.provider_tokens = None;
        }
        self.check_prefix(system, tools)
    }
}
