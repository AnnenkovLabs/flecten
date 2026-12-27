//! Shows the answer to the user, in their language when the run is translated.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::{Abort, Result};
use fl_events::EventKind;
use fl_events::event::MessageDisplay;
use fl_ports::{EventSink, RunLanguage};

use crate::translation::{TranslationStream, is_english};

/// The part of an answer a piece belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Channel {
    Reasoning,
    Text,
}

struct Screen {
    emit: EventSink,
    has_started: AtomicBool,
    /// What reached the screen, as answer and reasoning.
    seen: Mutex<(String, String)>,
}

impl Screen {
    fn show(&self, channel: Channel, text: String) {
        if text.is_empty() {
            return;
        }
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if channel == Channel::Reasoning {
            seen.1.push_str(&text);
            (self.emit)(EventKind::ReasoningDelta { text });
            return;
        }
        seen.0.push_str(&text);
        if !self.has_started.swap(true, Ordering::Relaxed) {
            (self.emit)(EventKind::MessageStarted);
        }
        (self.emit)(EventKind::MessageDelta { text });
    }
}

pub(super) struct Presentation {
    screen: Arc<Screen>,
    translation: Option<TranslationStream>,
}

impl Presentation {
    pub fn new(language: Option<&Arc<dyn RunLanguage>>, signal: &Abort, emit: EventSink) -> Self {
        let screen = Arc::new(Screen {
            emit,
            has_started: AtomicBool::new(false),
            seen: Mutex::default(),
        });
        let translation = language
            .filter(|language| !is_english(&language.language()))
            .map(|language| {
                let screen = screen.clone();
                let show = Arc::new(move |channel, text| screen.show(channel, text));
                TranslationStream::new(language.clone(), signal, show)
            });
        Self {
            screen,
            translation,
        }
    }

    pub fn text(&self, delta: String) {
        self.take(Channel::Text, delta);
    }

    pub fn reasoning(&self, delta: String) {
        self.take(Channel::Reasoning, delta);
    }

    fn take(&self, channel: Channel, delta: String) {
        match &self.translation {
            Some(translation) => translation.push(channel, &delta),
            None => self.screen.show(channel, delta),
        }
    }

    /// Ends the translation of a whole answer. When that fails the user gets the original.
    pub async fn finish(
        &self,
        text: &str,
        reasoning: &str,
        signal: &Abort,
    ) -> Result<Option<MessageDisplay>> {
        let Some(translation) = &self.translation else {
            return Ok(None);
        };
        if let Ok(display) = translation.finish().await {
            return Ok(Some(display));
        }
        signal.check()?;
        (self.screen.emit)(EventKind::MessageReset {
            reason: "translation_failed".to_owned(),
        });
        self.screen.show(Channel::Reasoning, reasoning.to_owned());
        self.screen.show(Channel::Text, text.to_owned());
        Ok(Some(MessageDisplay {
            text: text.to_owned(),
            reasoning: reasoning.to_owned(),
            summary: None,
        }))
    }

    /// The translated part of an answer that the user already reads.
    pub fn shown(&self) -> Option<MessageDisplay> {
        self.translation.as_ref()?;
        let seen = self.screen.seen.lock();
        let (text, reasoning) = seen.unwrap_or_else(PoisonError::into_inner).clone();
        Some(MessageDisplay {
            text,
            reasoning,
            summary: None,
        })
    }

    /// Stops a translation that nobody needs any more.
    pub async fn cancel(&self) {
        if let Some(translation) = &self.translation {
            translation.cancel().await;
        }
    }
}
