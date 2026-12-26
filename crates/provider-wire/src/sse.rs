//! Server-sent events from the body of an answer.

mod progress;
mod split_pair;

use std::collections::VecDeque;
use std::time::Duration;

use fl_base::strings::trim;
use fl_base::{Abort, Result};
use futures_util::StreamExt;
use futures_util::stream::{self, BoxStream};
use tokio::time::{Instant, timeout};

use self::split_pair::SplitPair;
use crate::error::FailureKind;
use crate::stream_end::stream_error;
use crate::transport::ByteStream;

/// One event; `event` is empty when the server did not name it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SseMessage {
    pub event: String,
    pub data: String,
}

/// The events of `body`. The stream fails with the reason of `signal` when that stops, and when
/// nothing but pings and empty pieces arrives for `idle`. Time that the reader takes does not count.
pub fn parse_sse(
    body: ByteStream,
    signal: Option<Abort>,
    idle: Option<Duration>,
) -> BoxStream<'static, Result<SseMessage>> {
    let idle = idle.filter(|idle| !idle.is_zero());
    let reader = Reader {
        body,
        signal: signal.unwrap_or_default(),
        idle,
        patience: idle.unwrap_or_default(),
        parser: Parser::default(),
        ended: false,
    };
    stream::unfold(reader, |mut reader| async move {
        let item = reader.next().await.transpose()?;
        Some((item, reader))
    })
    .boxed()
}

struct Reader {
    body: ByteStream,
    signal: Abort,
    idle: Option<Duration>,
    /// What is left of `idle` until the next event that moves the answer on.
    patience: Duration,
    parser: Parser,
    ended: bool,
}

impl Reader {
    async fn next(&mut self) -> Result<Option<SseMessage>> {
        let item = self.advance().await;
        if item.is_err() {
            self.ended = true;
            self.parser.ready.clear();
        }
        item
    }

    async fn advance(&mut self) -> Result<Option<SseMessage>> {
        loop {
            if !self.ended {
                self.signal.check()?;
            }
            if let Some(message) = self.parser.ready.pop_front() {
                if let Some(idle) = self.idle.filter(|_| progress::moves_on(&message)) {
                    self.patience = idle;
                }
                return Ok(Some(message));
            }
            if self.ended {
                return Ok(None);
            }
            match self.read().await? {
                Some(bytes) => self.parser.push(&bytes),
                None => {
                    self.ended = true;
                    self.parser.finish();
                }
            }
        }
    }

    async fn read(&mut self) -> Result<Option<bytes::Bytes>> {
        let started = Instant::now();
        let piece = async {
            match self.idle {
                Some(_) => timeout(self.patience, self.body.next()).await.ok(),
                None => Some(self.body.next().await),
            }
        };
        let piece = tokio::select! {
            biased;
            reason = self.signal.cancelled() => return Err(reason),
            piece = piece => piece,
        };
        self.patience = self.patience.saturating_sub(started.elapsed());
        match (piece, self.idle) {
            (Some(piece), _) => piece.transpose(),
            (None, idle) => {
                let ms = idle.unwrap_or_default().as_millis();
                let message = format!("provider stream stalled after {ms}ms");
                Err(stream_error(FailureKind::Timeout, message))
            }
        }
    }
}

/// Turns bytes into events. Lines end with LF, CR or CRLF, also when a piece ends between the two.
#[derive(Default)]
struct Parser {
    line: Vec<u8>,
    is_after_cr: bool,
    is_started: bool,
    event: String,
    data: Option<String>,
    split_pair: SplitPair,
    ready: VecDeque<SseMessage>,
}

impl Parser {
    fn push(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        if self.is_after_cr && !rest.is_empty() {
            rest = rest.strip_prefix(b"\n").unwrap_or(rest);
            self.is_after_cr = false;
        }
        while let Some(end) = rest.iter().position(|byte| matches!(byte, b'\n' | b'\r')) {
            self.line.extend_from_slice(&rest[..end]);
            self.end_line();
            let is_cr = rest[end] == b'\r';
            rest = &rest[end + 1..];
            if is_cr {
                self.is_after_cr = rest.is_empty();
                rest = rest.strip_prefix(b"\n").unwrap_or(rest);
            }
        }
        self.line.extend_from_slice(rest);
    }

    /// The last event does not need its empty line.
    fn finish(&mut self) {
        self.end_line();
        self.dispatch();
    }

    fn end_line(&mut self) {
        let mut bytes = std::mem::take(&mut self.line);
        let line = String::from_utf8_lossy(&bytes);
        let mut line = line.as_ref();
        if !std::mem::replace(&mut self.is_started, true) {
            line = line.strip_prefix('\u{feff}').unwrap_or(line);
        }
        if line.is_empty() {
            self.dispatch();
        } else if let Some(name) = line.strip_prefix("event:") {
            trim(name).clone_into(&mut self.event);
        } else if let Some(value) = line.strip_prefix("data:") {
            let value = value.strip_prefix(' ').unwrap_or(value);
            match &mut self.data {
                Some(data) => {
                    data.push('\n');
                    data.push_str(value);
                }
                None => self.data = Some(value.to_owned()),
            }
        }
        bytes.clear();
        self.line = bytes;
    }

    fn dispatch(&mut self) {
        let event = std::mem::take(&mut self.event);
        if let Some(data) = self.data.take() {
            let data = self.split_pair.join(data);
            self.ready.push_back(SseMessage { event, data });
        }
    }
}
