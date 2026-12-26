//! How long a call stays with a terminal: until its command is over, asks for input or falls quiet.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, Result};
use fl_exec::{CommandCompletion, command_completion};
use fl_ports::{Subscription, TerminalEvent, TerminalSession};
use fl_text::strip_ansi;
use tokio::sync::watch;
use tokio::time::{Instant, interval_at, sleep, sleep_until};

const MAX_WRITE_WAIT: Duration = Duration::from_secs(1);
/// Input counts as answered once the output is quiet for this long.
const OUTPUT_QUIET: Duration = Duration::from_millis(80);
/// A command that runs without output for this long may wait for input.
const INPUT_IDLE: Duration = Duration::from_millis(1500);
const INPUT_PROBE: Duration = Duration::from_millis(500);

/// Output without control sequences and carriage returns.
pub(super) fn plain(output: &str) -> String {
    strip_ansi(output).replace("\r\n", "\n").replace('\r', "")
}

/// What a terminal did since somebody looks at it.
#[derive(Clone, Copy, Default)]
struct Activity {
    last_output: Option<Instant>,
    ended: bool,
}

fn follow(session: &dyn TerminalSession) -> (watch::Receiver<Activity>, Subscription) {
    let (sender, receiver) = watch::channel(Activity::default());
    let subscription = session.on_event(Arc::new(move |event| {
        sender.send_modify(|activity| match event {
            TerminalEvent::Data { .. } => activity.last_output = Some(Instant::now()),
            TerminalEvent::Exit { .. } | TerminalEvent::Error { .. } => activity.ended = true,
        });
    }));
    (receiver, subscription)
}

/// Types `input` and waits a moment for the answer; a silent command need not give one.
pub(super) async fn write_and_wait(
    session: &dyn TerminalSession,
    input: &str,
    signal: &Abort,
) -> Result<()> {
    if signal.is_aborted() {
        return Ok(());
    }
    let (mut activity, _subscription) = follow(session);
    session.write(input)?;
    let settled = async {
        while activity.changed().await.is_ok() && !activity.borrow_and_update().ended {
            let quiet = tokio::time::timeout(OUTPUT_QUIET, activity.changed());
            match quiet.await {
                Err(_) => return,
                Ok(_) => activity.mark_changed(),
            }
        }
    };
    tokio::select! {
        () = settled => {}
        () = sleep(MAX_WRITE_WAIT) => {}
        _ = signal.cancelled() => {}
    }
    Ok(())
}

/// Why a call no longer waits for a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Waited {
    /// The command is over, or the time, or the call.
    Settled,
    /// The command reads the terminal.
    Input,
}

/// A command typed into a terminal: where its output starts and the mark that ends it.
pub(super) struct Typed<'a> {
    pub session: &'a dyn TerminalSession,
    pub marker: &'a str,
    pub cursor: u64,
}

impl Typed<'_> {
    /// The output of the command so far.
    pub fn output(&self) -> String {
        self.session.output_since(self.cursor)
    }

    /// Looks for the mark in the output after `scanned` and moves it on.
    fn completed(&self, scanned: &mut u64) -> bool {
        let overlap = self.marker.len() as u64 + 128;
        let end = self.session.output_cursor();
        let text = plain(&self.session.output_since(*scanned));
        *scanned = self.cursor.max(end.saturating_sub(overlap));
        command_completion(&text, self.marker).is_some()
    }

    pub async fn wait(&self, limit: Duration, signal: &Abort) -> Waited {
        let session = self.session;
        let (mut activity, _subscription) = follow(session);
        let started = Instant::now();
        let deadline = started + limit;
        let mut scanned = self.cursor;
        let mut probe = interval_at(started + INPUT_PROBE, INPUT_PROBE);
        if signal.is_aborted() || !session.snapshot().running || self.completed(&mut scanned) {
            return Waited::Settled;
        }
        loop {
            tokio::select! {
                _ = signal.cancelled() => return Waited::Settled,
                () = sleep_until(deadline) => return Waited::Settled,
                followed = activity.changed() => {
                    let ended = followed.is_err() || activity.borrow_and_update().ended;
                    if ended || self.completed(&mut scanned) {
                        return Waited::Settled;
                    }
                }
                _ = probe.tick() => {
                    let last = activity.borrow().last_output.unwrap_or(started);
                    if last.elapsed() < INPUT_IDLE || !session.waits_for_input().await {
                        continue;
                    }
                    if !self.completed(&mut scanned) {
                        return Waited::Input;
                    }
                    return Waited::Settled;
                }
            }
        }
    }
}

/// The output without the line that marks its end.
pub(super) fn without_mark(text: &str, end: Option<&CommandCompletion>) -> String {
    let mut text = text.to_owned();
    if let Some(end) = end {
        text.replace_range(end.range.clone(), "");
    }
    text.truncate(text.trim_end_matches(fl_base::strings::is_space).len());
    text
}
