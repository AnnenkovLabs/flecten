//! Translates an answer while it is still written.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{Abort, BoxFuture, Error, Result, task, utf16};
use fl_events::event::MessageDisplay;
use fl_ports::RunLanguage;
use tokio::task::JoinHandle;

use super::prefix::stable_prefix;
use crate::stream::Channel;

/// Shorter pieces cost a request each and read worse.
const MIN_BLOCK: usize = 160;

/// Shows a finished piece of the translation.
pub(crate) type ShowPiece = Arc<dyn Fn(Channel, String) + Send + Sync>;

/// A value for each part of an answer.
#[derive(Default)]
struct Both<T> {
    text: T,
    reasoning: T,
}

impl<T> Both<T> {
    fn of(&mut self, channel: Channel) -> &mut T {
        match channel {
            Channel::Text => &mut self.text,
            Channel::Reasoning => &mut self.reasoning,
        }
    }
}

#[derive(Default)]
struct State {
    pending: Both<String>,
    source: Both<String>,
    display: Both<String>,
    /// Bytes that have to wait before another look: a long block is not read again for every word.
    next_look: Both<usize>,
    failure: Option<Error>,
    /// The answer is whole, so what is left can be translated as it is.
    is_ending: bool,
    is_running: bool,
    worker: Option<JoinHandle<()>>,
}

struct Shared {
    language: Arc<dyn RunLanguage>,
    signal: Abort,
    show: ShowPiece,
    state: Mutex<State>,
}

/// One request at a time: what arrives during it goes into the next one.
pub(crate) struct TranslationStream(Arc<Shared>);

impl TranslationStream {
    /// `signal` is that of the run.
    pub fn new(language: Arc<dyn RunLanguage>, signal: &Abort, show: ShowPiece) -> Self {
        Self(Arc::new(Shared {
            language,
            signal: signal.child(),
            show,
            state: Mutex::default(),
        }))
    }

    pub fn push(&self, channel: Channel, delta: &str) {
        let mut state = self.0.state();
        state.source.of(channel).push_str(delta);
        state.pending.of(channel).push_str(delta);
        self.0.start(&mut state);
    }

    /// Translates the rest and gives the whole translation.
    pub async fn finish(&self) -> Result<MessageDisplay> {
        let worker = {
            let mut state = self.0.state();
            state.is_ending = true;
            self.0.start(&mut state);
            state.worker.take()
        };
        if let Some(worker) = worker {
            let _ = worker.await;
        }
        let mut state = self.0.state();
        if let Some(error) = state.failure.take() {
            return Err(error);
        }
        let (source, display) = (
            std::mem::take(&mut state.source),
            std::mem::take(&mut state.display),
        );
        drop(state);
        self.0.signal.check()?;
        self.0.language.remember(&source.text, &display.text);
        self.0
            .language
            .remember(&source.reasoning, &display.reasoning);
        Ok(MessageDisplay {
            text: display.text,
            reasoning: display.reasoning,
            summary: None,
        })
    }

    /// Stops the request that runs and waits for its end.
    pub fn cancel(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.0.signal.cancel();
            let worker = self.0.state().worker.take();
            if let Some(worker) = worker {
                let _ = worker.await;
            }
        })
    }
}

impl Drop for TranslationStream {
    fn drop(&mut self) {
        self.0.signal.cancel();
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn start(self: &Arc<Self>, state: &mut State) {
        if state.is_running || state.failure.is_some() {
            return;
        }
        let Some(block) = take_block(state) else {
            return;
        };
        state.is_running = true;
        let shared = self.clone();
        state.worker = Some(task::spawn(
            "answer translation",
            Box::pin(async move { shared.translate(block).await }),
        ));
    }

    async fn translate(&self, mut block: (Channel, String)) {
        loop {
            let (channel, text) = &block;
            let translated = self.language.output(text, self.signal.clone()).await;
            match translated.and_then(|text| self.signal.check().map(|()| text)) {
                Ok(translated) => {
                    self.state().display.of(*channel).push_str(&translated);
                    (self.show)(*channel, translated);
                }
                Err(error) => {
                    let mut state = self.state();
                    state.failure = Some(error);
                    state.is_running = false;
                    return;
                }
            }
            let mut state = self.state();
            match take_block(&mut state) {
                Some(next) => block = next,
                None => {
                    state.is_running = false;
                    return;
                }
            }
        }
    }
}

/// Takes the text that can be translated now, the reasoning first.
fn take_block(state: &mut State) -> Option<(Channel, String)> {
    let is_ending = state.is_ending;
    [Channel::Reasoning, Channel::Text]
        .into_iter()
        .find_map(|channel| {
            let next_look = state.next_look.of(channel);
            let pending = state.pending.of(channel);
            let size = if is_ending {
                pending.len()
            } else if pending.len() >= *next_look && utf16::len(pending) >= MIN_BLOCK {
                stable_prefix(pending)
            } else {
                return None;
            };
            *next_look = if size == 0 {
                pending.len() + pending.len() / 8
            } else {
                0
            };
            (size > 0).then(|| (channel, pending.drain(..size).collect()))
        })
}
