//! Holds the output of a command back until whole secrets can be found in it.

use std::sync::Arc;

use fl_ports::{OutputChannel, OutputGuard, PROTECTED_OUTPUT_TRUNCATED};

use super::Vault;

const LIMIT: usize = 2 * 1024 * 1024;

pub(super) struct Buffer {
    vault: Arc<Vault>,
    /// The text of each pipe, in the order they first wrote.
    channels: Vec<(OutputChannel, String)>,
    bytes: usize,
    state: State,
}

#[derive(PartialEq)]
enum State {
    Open,
    Overflow,
    Finished,
}

impl Buffer {
    pub fn new(vault: Arc<Vault>) -> Self {
        Self {
            vault,
            channels: Vec::new(),
            bytes: 0,
            state: State::Open,
        }
    }
}

impl OutputGuard for Buffer {
    fn push(&mut self, text: &str, channel: OutputChannel) {
        if self.state != State::Open || text.is_empty() {
            return;
        }
        self.bytes += text.len();
        if self.bytes > LIMIT {
            // shortcut: all of it is dropped, because even a whole line can be a part of a longer
            // secret; a scanner that works piece by piece could keep the rest.
            self.state = State::Overflow;
            self.channels.clear();
            return;
        }
        match self
            .channels
            .iter_mut()
            .find(|(known, _)| *known == channel)
        {
            Some((_, whole)) => whole.push_str(text),
            None => self.channels.push((channel, text.to_owned())),
        }
    }

    fn finish(&mut self) -> String {
        let channels = std::mem::take(&mut self.channels);
        match std::mem::replace(&mut self.state, State::Finished) {
            State::Finished => return String::new(),
            State::Overflow => return PROTECTED_OUTPUT_TRUNCATED.to_owned(),
            State::Open => {}
        }
        let texts: Vec<_> = channels
            .iter()
            .map(|(_, text)| fl_text::strip_ansi(text))
            .collect();
        // A secret that one pipe names can stand bare in the other.
        for text in &texts {
            self.vault.learn(text);
        }
        texts.iter().map(|text| self.vault.mask(text)).collect()
    }
}
