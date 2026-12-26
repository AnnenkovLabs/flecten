//! Lines of a stream, each within a limit, so that input without line ends cannot fill the memory.

use bytes::BytesMut;
use fl_base::strings;
use tokio::io::{AsyncRead, AsyncReadExt};

use super::MAX_IPC_LINE_BYTES;

const CHUNK: usize = 64 * 1024;

/// What the stream had next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputLine {
    /// A line without its end.
    Text(String),
    /// The rest of the stream, which had no line end.
    Tail(String),
    /// A line over the limit. It is skipped.
    Oversize,
}

/// Reads lines of UTF-8 text.
pub struct LineReader {
    input: Box<dyn AsyncRead + Send + Unpin>,
    max_bytes: usize,
    buffer: BytesMut,
    /// The buffer has no line end before this place.
    searched: usize,
    /// The rest of a line that was too long is still coming.
    skipping: bool,
}

impl LineReader {
    /// Lines may have up to 4 MiB.
    pub fn new(input: Box<dyn AsyncRead + Send + Unpin>) -> Self {
        Self::with_limit(input, MAX_IPC_LINE_BYTES)
    }

    pub fn with_limit(input: Box<dyn AsyncRead + Send + Unpin>, max_bytes: usize) -> Self {
        Self {
            input,
            max_bytes,
            buffer: BytesMut::new(),
            searched: 0,
            skipping: false,
        }
    }

    /// The next line, or nothing at the end. A dropped call loses no input.
    pub async fn next(&mut self) -> Option<InputLine> {
        loop {
            let unsearched = &self.buffer[self.searched..];
            if let Some(end) = unsearched.iter().position(|byte| *byte == b'\n') {
                let line = self.buffer.split_to(self.searched + end + 1);
                self.searched = 0;
                if std::mem::take(&mut self.skipping) {
                    continue;
                }
                return Some(self.checked(&line[..line.len() - 1], InputLine::Text));
            }
            self.searched = self.buffer.len();
            if self.skipping {
                self.buffer.clear();
                self.searched = 0;
            } else if self.buffer.len() > self.max_bytes {
                self.skipping = true;
                return Some(InputLine::Oversize);
            }
            self.buffer.reserve(CHUNK);
            // A stream that fails ends like one that was closed.
            if self.input.read_buf(&mut self.buffer).await.unwrap_or(0) == 0 {
                let rest = self.buffer.split();
                self.searched = 0;
                return (!rest.is_empty()).then(|| self.checked(&rest, InputLine::Tail));
            }
        }
    }

    fn checked(&self, line: &[u8], kind: fn(String) -> InputLine) -> InputLine {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.len() > self.max_bytes {
            return InputLine::Oversize;
        }
        kind(strings::lossy(line.to_vec()))
    }
}
