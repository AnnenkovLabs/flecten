//! Goes through a journal line by line with one buffer, however long the journal is.

use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind};
use std::path::Path;

use fl_base::{Error, Result};

const BUFFER: usize = 128 * 1024;

/// Calls `visit` with the number, counted from 1, and the bytes of every line that is not blank.
/// A journal that does not exist has no lines.
pub(crate) fn each_line(
    path: &Path,
    visit: &mut dyn FnMut(u64, &[u8]) -> Result<()>,
) -> Result<()> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(Error::file("read", path, error)),
    };
    let mut reader = BufReader::with_capacity(BUFFER, file);
    let mut buffer = Vec::new();
    let mut number = 0;
    loop {
        buffer.clear();
        let read = reader.read_until(b'\n', &mut buffer);
        if read.map_err(|error| Error::file("read", path, error))? == 0 {
            return Ok(());
        }
        number += 1;
        let line = buffer.trim_ascii();
        if !line.is_empty() {
            visit(number, line)?;
        }
    }
}

/// The start of a line, enough to know whether the rest is worth reading.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Head<'a> {
    pub seq: u64,
    pub kind: &'a str,
    /// The type of the event inside a `worker.event`.
    pub nested: Option<&'a str>,
}

/// Reads the start of a whole line in the order this program writes the fields. A line in any other
/// form gives nothing and has to be parsed.
pub(crate) fn head(line: &[u8]) -> Option<Head<'_>> {
    let mut at = Cursor(line);
    at.skip(br#"{"seq":"#)?;
    let seq = at.number()?;
    at.skip(br#","ts":""#)?;
    at.plain_text()?;
    at.skip(br#","schemaVersion":"#)?;
    at.number().filter(|version| *version > 0)?;
    at.skip(br#","sessionId":""#)?;
    at.plain_text()?;
    at.skip(br#","event":{"type":""#)?;
    let kind = at.plain_text()?;
    line.ends_with(b"}}").then(|| Head {
        seq,
        kind,
        nested: at.nested_type(),
    })
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn skip(&mut self, expected: &[u8]) -> Option<()> {
        self.0 = self.0.strip_prefix(expected)?;
        Some(())
    }

    fn number(&mut self) -> Option<u64> {
        let digits = self.0.iter().take_while(|byte| byte.is_ascii_digit());
        let (number, rest) = self.0.split_at(digits.count());
        self.0 = rest;
        std::str::from_utf8(number).ok()?.parse().ok()
    }

    /// A string without escapes, up to and with its closing quote.
    fn plain_text(&mut self) -> Option<&'a str> {
        let end = self
            .0
            .iter()
            .position(|byte| matches!(byte, b'"' | b'\\'))?;
        let (text, rest) = self.0.split_at(end);
        self.0 = rest.strip_prefix(b"\"")?;
        std::str::from_utf8(text).ok()
    }

    fn nested_type(&mut self) -> Option<&'a str> {
        self.skip(br#","sessionId":""#)?;
        self.plain_text()?;
        self.skip(br#","event":{"type":""#)?;
        self.plain_text()
    }
}
