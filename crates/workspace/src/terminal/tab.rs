//! One tab of the IDE terminal: its buffer and what the window hears about it.

use std::sync::Arc;

use fl_base::redact::RedactionStream;
use fl_base::time::now_ms;
use fl_base::utf16;
use fl_exec::shell_name;
use fl_ports::{CloseTerminal, Subscription, TerminalEvent, TerminalSession};
use fl_proto::terminal::{TerminalOwner, TerminalRole, TerminalStreamEvent, TerminalTabInfo};

/// Past this many UTF-16 units the buffer is cut down to the second figure.
const MAX_BUFFER_UNITS: usize = 256 * 1024;
const TRIM_TARGET_UNITS: usize = 192 * 1024;

/// The output a tab keeps. Cursors count UTF-16 units from the first byte of the shell.
#[derive(Default)]
pub(super) struct Buffer {
    text: String,
    units: usize,
    /// Units that were cut off the front.
    base: usize,
}

impl Buffer {
    pub fn push(&mut self, chunk: &str) {
        self.text.push_str(chunk);
        self.units += utf16::len(chunk);
        if self.units > MAX_BUFFER_UNITS {
            let cut = utf16::byte_index(&self.text, self.units - TRIM_TARGET_UNITS);
            // At a line break, so no control sequence is left without its start.
            let cut = self.text[cut..].find('\n').map_or(cut, |at| cut + at + 1);
            let dropped = utf16::len(&self.text[..cut]);
            self.text.drain(..cut);
            self.units -= dropped;
            self.base += dropped;
        }
    }

    pub fn end(&self) -> u64 {
        (self.base + self.units) as u64
    }

    /// What came after `cursor`, and whether the reader has to start over.
    pub fn since(&self, cursor: u64) -> (&str, bool) {
        if cursor < self.base as u64 || cursor > self.end() {
            return (&self.text, true);
        }
        let start = utf16::byte_index(&self.text, cursor as usize - self.base);
        (&self.text[start..], false)
    }
}

/// Whether input leaves unsent text on the line: after Enter or Ctrl+C there is none. Focus and
/// cursor reports the window sends by itself are not typing.
pub(super) fn leaves_draft(data: &str, before: bool) -> bool {
    let report = data == "\x1b[I"
        || data == "\x1b[O"
        || (data.starts_with('\x1b') && (data.ends_with('R') || data.ends_with('c')));
    if report {
        return before;
    }
    !(data.ends_with('\r') || data.ends_with('\x03'))
}

pub(super) struct Tab {
    pub id: String,
    pub pty_id: String,
    pub owner: TerminalOwner,
    pub session_id: Option<String>,
    pub role: Option<TerminalRole>,
    pub title: String,
    pub custom_title: bool,
    pub shell: String,
    pub cwd: String,
    pub cols: u32,
    pub rows: u32,
    pub running: bool,
    pub exit_code: Option<i64>,
    pub signal: Option<String>,
    pub created_at: i64,
    pub last_activity_at: i64,
    pub buffer: Buffer,
    pub epoch: i64,
    /// Output not yet sent to the window.
    pub pending: String,
    pub flushing: bool,
    pub session: Option<Arc<dyn TerminalSession>>,
    pub subscription: Option<Subscription>,
    /// Which attachment of a shell the tab listens to.
    pub binding: u64,
    pub close_owner: Option<CloseTerminal>,
    /// Only the terminals of agents are redacted.
    pub redactor: Option<RedactionStream>,
    pub opened_by_agent: bool,
    /// Someone typed on the current line and has not submitted or cancelled it.
    pub draft: bool,
}

impl Tab {
    pub fn new(id: String, pty_id: String, owner: TerminalOwner) -> Self {
        let now = now_ms();
        Self {
            id,
            pty_id,
            owner,
            session_id: None,
            role: None,
            title: String::new(),
            custom_title: false,
            shell: String::new(),
            cwd: String::new(),
            cols: 0,
            rows: 0,
            running: true,
            exit_code: None,
            signal: None,
            created_at: now,
            last_activity_at: now,
            buffer: Buffer::default(),
            epoch: 0,
            pending: String::new(),
            flushing: false,
            session: None,
            subscription: None,
            binding: 0,
            close_owner: None,
            redactor: None,
            opened_by_agent: false,
            draft: false,
        }
    }

    pub fn running_now(&self) -> bool {
        self.session
            .as_ref()
            .map_or(self.running, |session| session.snapshot().running)
    }

    pub fn info(&self) -> TerminalTabInfo {
        let name = shell_name(&self.shell);
        TerminalTabInfo {
            id: self.id.clone(),
            pty_id: self.pty_id.clone(),
            owner: self.owner,
            session_id: self.session_id.clone(),
            role: self.role,
            title: self.title.clone(),
            shell: self.shell.clone(),
            shell_name: if name.is_empty() { "shell" } else { name }.into(),
            cwd: self.cwd.clone(),
            cols: self.cols,
            rows: self.rows,
            running: self.running_now(),
            exit_code: self.exit_code,
            signal: self.signal.clone(),
            created_at: self.created_at,
            last_activity_at: self.last_activity_at,
            opened_by_agent: self.opened_by_agent.then_some(true),
            busy: None,
        }
    }

    /// Takes output that is already safe to show.
    fn keep(&mut self, chunk: &str) {
        self.buffer.push(chunk);
        self.pending.push_str(chunk);
    }

    pub fn take_pending(&mut self) -> Option<TerminalStreamEvent> {
        (!self.pending.is_empty()).then(|| TerminalStreamEvent::Data {
            id: self.id.clone(),
            data: std::mem::take(&mut self.pending),
            cursor: self.buffer.end(),
        })
    }

    pub fn detach(&mut self) {
        self.binding = 0;
        self.subscription = None;
        self.session = None;
    }

    /// Follows one event of the shell and says what to send at once. `true` in the second place
    /// means output waits to be sent.
    pub fn follow(&mut self, event: &TerminalEvent) -> (Vec<TerminalStreamEvent>, bool) {
        let mut send = Vec::new();
        match event {
            TerminalEvent::Data { data, .. } => {
                let chunk = match &mut self.redactor {
                    Some(redactor) => redactor.push(data),
                    None => data.clone(),
                };
                if chunk.is_empty() {
                    return (send, false);
                }
                self.last_activity_at = now_ms();
                self.keep(&chunk);
                return (send, true);
            }
            TerminalEvent::Exit {
                exit_code, signal, ..
            } => {
                if let Some(tail) = self.redactor.as_mut().map(RedactionStream::finish)
                    && !tail.is_empty()
                {
                    self.keep(&tail);
                }
                send.extend(self.take_pending());
                self.running = false;
                self.exit_code = exit_code.map(i64::from);
                self.signal.clone_from(signal);
                send.push(TerminalStreamEvent::Exit {
                    id: self.id.clone(),
                    exit_code: self.exit_code,
                    signal: self.signal.clone(),
                });
            }
            TerminalEvent::Error { message } => {
                send.extend(self.take_pending());
                self.running = false;
                send.push(TerminalStreamEvent::Error {
                    id: self.id.clone(),
                    message: message.clone(),
                });
            }
        }
        self.last_activity_at = now_ms();
        (send, false)
    }
}
