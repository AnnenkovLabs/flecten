//! The lines a running command prints, as they arrive.

use fl_base::redact::redact;
use fl_base::strings::Utf8Decoder;

use super::LineSink;

pub(super) struct LineReader {
    sink: Option<LineSink>,
    decoder: Utf8Decoder,
    pending: String,
    /// The current line grew over the limit and is dropped as a whole.
    overflow: bool,
    limit: usize,
}

impl LineReader {
    pub(super) fn new(sink: Option<LineSink>, limit: usize) -> Self {
        let decoder = Utf8Decoder::new();
        Self {
            sink,
            decoder,
            pending: String::new(),
            overflow: false,
            limit,
        }
    }

    pub(super) fn push(&mut self, bytes: &[u8]) {
        if self.sink.is_some() {
            let text = self.decoder.push(bytes);
            self.read(&text, false);
        }
    }

    pub(super) fn finish(&mut self) {
        let text = self.decoder.finish();
        self.read(&text, true);
    }

    fn read(&mut self, text: &str, end: bool) {
        let Some(sink) = &self.sink else { return };
        let mut lines = text.split('\n').peekable();
        while let Some(line) = lines.next() {
            self.overflow |= self.pending.len() + line.len() > self.limit;
            if !self.overflow {
                self.pending.push_str(line);
            }
            if end || lines.peek().is_some() {
                let trimmed = self.pending.trim_end();
                if !self.overflow && !trimmed.is_empty() {
                    sink(redact(trimmed).into_owned());
                }
                self.pending.clear();
                self.overflow = false;
            }
        }
    }
}
