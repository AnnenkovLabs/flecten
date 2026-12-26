//! Lines of text out of a stream of bytes.

use crate::{Result, strings, utf16};
use tokio::io::{AsyncRead, AsyncReadExt};

/// Splits a byte stream into lines until it ends. Multi-byte characters that straddle two reads are
/// decoded whole, blank lines are skipped, and a line without an end never holds more than
/// `max_chars` UTF-16 units: the rest of it is dropped and `on_oversize` runs once.
pub async fn pump_lines(
    mut stream: Box<dyn AsyncRead + Send + Unpin>,
    max_chars: usize,
    on_line: Box<dyn Fn(&str) + Send>,
    on_oversize: Box<dyn Fn() + Send>,
) -> Result<()> {
    let mut chunk = vec![0; 64 * 1024];
    let mut lines = Lines {
        kept: Vec::new(),
        units: 0,
        skipping: false,
        max_chars,
        on_line,
        on_oversize,
    };
    loop {
        match stream.read(&mut chunk).await? {
            0 => break,
            size => lines.push(&chunk[..size]),
        }
    }
    if !lines.kept.is_empty() {
        lines.take(&[]);
    }
    Ok(())
}

struct Lines {
    /// The beginning of a line whose end has not arrived.
    kept: Vec<u8>,
    units: usize,
    /// The line is too long: nothing of it counts until its end.
    skipping: bool,
    max_chars: usize,
    on_line: Box<dyn Fn(&str) + Send>,
    on_oversize: Box<dyn Fn() + Send>,
}

impl Lines {
    fn push(&mut self, mut bytes: &[u8]) {
        while let Some(end) = bytes.iter().position(|byte| *byte == b'\n') {
            self.take(&bytes[..end]);
            bytes = &bytes[end + 1..];
        }
        if self.skipping {
            return;
        }
        self.kept.extend_from_slice(bytes);
        self.units += utf16::len_bytes(bytes);
        if self.units > self.max_chars {
            self.kept = Vec::new();
            self.units = 0;
            self.skipping = true;
            (self.on_oversize)();
        }
    }

    /// Ends the current line with `rest`.
    fn take(&mut self, rest: &[u8]) {
        let mut line = std::mem::take(&mut self.kept);
        self.units = 0;
        if std::mem::take(&mut self.skipping) {
            return;
        }
        line.extend_from_slice(rest);
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        let line = strings::lossy(line);
        if !strings::trim(&line).is_empty() {
            (self.on_line)(&line);
        }
    }
}
