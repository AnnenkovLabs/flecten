//! One terminal with its shell.

mod run;
mod start;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{BoxFuture, Error, Result};
use fl_ports::{KillSignal, Subscription, TerminalEvent, TerminalSession, TerminalSnapshot};
use tokio::sync::watch;

use super::buffer::OutputBuffer;
use super::foreground::waits_for_input;
use super::listeners::Listeners;
use super::pty::Pty;
use super::screen::Vt100Screen;
use crate::process::{DRAIN, ProcessExit, ResourceMonitor};

const STOP_GRACE: Duration = Duration::from_millis(200);

type Listener = Arc<dyn Fn(&TerminalEvent) + Send + Sync>;

/// A shell on a pseudo terminal, with its output and the screen it draws.
pub(super) struct PtySession(Arc<Shared>);

struct Shared {
    id: String,
    cwd: PathBuf,
    shell: String,
    scrollback: u32,
    ansi: bool,
    started_at: i64,
    root: u32,
    pty: Mutex<Option<Pty>>,
    state: Mutex<State>,
    finished: watch::Sender<bool>,
    listeners: Listeners<Listener>,
}

struct State {
    cols: u16,
    rows: u16,
    output: OutputBuffer,
    screen: Vt100Screen,
    running: bool,
    finished: bool,
    /// The forced end after a polite signal is already on its way.
    escalates: bool,
    exit: ProcessExit,
    timed_out: bool,
    /// The broken limit that ended the shell.
    error: Option<String>,
    monitor: Option<ResourceMonitor>,
}

impl TerminalSession for PtySession {
    fn id(&self) -> &str {
        &self.0.id
    }

    fn pid(&self) -> Option<u32> {
        Some(self.0.root)
    }

    fn shell_path(&self) -> &str {
        &self.0.shell
    }

    fn write(&self, data: &str) -> Result<()> {
        if let Some(pty) = self.0.pty().as_ref() {
            pty.write(data);
        }
        Ok(())
    }

    fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        positive(cols, "cols")?;
        positive(rows, "rows")?;
        let mut state = self.0.lock();
        (state.cols, state.rows) = (cols, rows);
        state.screen.resize(cols, rows);
        drop(state);
        match self.0.pty().as_ref() {
            Some(pty) => pty.resize(cols, rows),
            None => Ok(()),
        }
    }

    fn kill(&self, signal: KillSignal) {
        self.0.signal(signal);
        if signal != KillSignal::Terminate || std::mem::replace(&mut self.0.lock().escalates, true)
        {
            return;
        }
        let session = self.0.clone();
        fl_base::task::spawn(
            "forced end of a terminal",
            Box::pin(async move {
                if !session.finished_within(STOP_GRACE).await {
                    session.signal(KillSignal::Kill);
                }
            }),
        );
    }

    fn on_event(&self, listener: Listener) -> Subscription {
        self.0.listeners.add(listener)
    }

    fn output_cursor(&self) -> u64 {
        self.0.lock().output.cursor()
    }

    fn output_since(&self, cursor: u64) -> String {
        self.0.lock().output.since(cursor).to_owned()
    }

    fn snapshot(&self) -> TerminalSnapshot {
        let session = &self.0;
        let state = session.lock();
        TerminalSnapshot {
            id: session.id.clone(),
            cwd: session.cwd.to_string_lossy().into_owned(),
            cols: state.cols,
            rows: state.rows,
            scrollback: session.scrollback,
            output: state.output.marked(),
            plain_text: state.screen.render(),
            truncated: state.output.dropped_lines() > 0,
            dropped_lines: state.output.dropped_lines(),
            truncation_marker: state.output.marker(),
            running: state.running,
            started_at: session.started_at,
            exit_code: state.exit.code,
            signal: state.exit.signal.clone(),
            timed_out: state.timed_out,
            error: state.error.clone(),
        }
    }

    fn waits_for_input(&self) -> BoxFuture<'static, bool> {
        if !self.0.lock().running {
            return Box::pin(std::future::ready(false));
        }
        let root = self.0.root;
        let look = fl_base::task::blocking(
            "look at the input of a terminal",
            Box::new(move || Ok(waits_for_input(root))),
        );
        Box::pin(async move { look.await.unwrap_or(false) })
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        let session = self.0.clone();
        session.signal(KillSignal::Terminate);
        let ending = fl_base::task::spawn(
            "end of a terminal",
            Box::pin(async move {
                if !session.finished_within(STOP_GRACE).await {
                    session.signal(KillSignal::Kill);
                    session.finished_within(STOP_GRACE * 2 + DRAIN).await;
                }
                session.lock().running = false;
                session.close();
                drop(session.listeners.take());
            }),
        );
        Box::pin(async move {
            let _ = ending.await;
        })
    }
}

fn positive<T: Copy + PartialEq + From<u8>>(value: T, name: &str) -> Result<T> {
    if value == T::from(0) {
        return Err(Error::invalid(format!("{name} must be a positive integer")));
    }
    Ok(value)
}
