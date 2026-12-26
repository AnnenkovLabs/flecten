use std::io::{ErrorKind, Read};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::strings::Utf8Decoder;
use fl_ports::{KillSignal, TerminalEvent, TerminalLimits};
use fl_text::AnsiStripper;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

use super::super::pty::Pty;
use super::{STOP_GRACE, Shared, State};
use crate::process::{DRAIN, ProcessExit, ResourceMonitor, kill_process_tree};

const MONITOR_INTERVAL: Duration = Duration::from_millis(250);

impl Shared {
    pub(super) fn watch_limits(self: &Arc<Self>, limits: TerminalLimits) {
        let session = Arc::downgrade(self);
        let monitor = ResourceMonitor::start(
            self.root,
            cfg!(unix),
            limits,
            MONITOR_INTERVAL,
            Box::new(move |message| {
                let Some(session) = session.upgrade() else {
                    return;
                };
                let mut state = session.lock();
                if state.finished || state.error.is_some() {
                    return;
                }
                state.error = Some(message);
                drop(state);
                session.signal(KillSignal::Kill);
            }),
        );
        self.lock().monitor = Some(monitor);
    }

    pub(super) async fn run(
        self: Arc<Self>,
        exit: oneshot::Receiver<ProcessExit>,
        drained: oneshot::Receiver<()>,
        limit: Option<Duration>,
    ) {
        let exit = tokio::select! {
            exit = exit => exit.unwrap_or_default(),
            () = self.limit_time(limit) => return,
        };
        self.signal(KillSignal::Kill);
        if cfg!(windows) {
            // The reader comes to an end only once the console is closed.
            self.close();
        }
        let _ = timeout(DRAIN, drained).await;
        let mut state = self.lock();
        state.running = false;
        state.finished = true;
        state.exit = exit.clone();
        let timed_out = state.timed_out;
        let monitor = state.monitor.take();
        drop(state);
        drop(monitor);
        self.close();
        self.emit(&TerminalEvent::Exit {
            exit_code: exit.code,
            signal: exit.signal,
            timed_out,
        });
        self.finished.send_replace(true);
    }

    /// Ends the shell after its time. Never resolves: the end of the process ends the wait.
    async fn limit_time(&self, limit: Option<Duration>) {
        if let Some(limit) = limit {
            sleep(limit).await;
            self.lock().timed_out = true;
            self.signal(KillSignal::Terminate);
            sleep(STOP_GRACE).await;
            self.signal(KillSignal::Kill);
        }
        std::future::pending().await
    }

    pub(super) fn read(&self, mut pipe: Box<dyn Read + Send>) {
        let mut decoder = Utf8Decoder::without_mark();
        let mut stripper = AnsiStripper::default();
        let mut buffer = vec![0; 16 * 1024];
        loop {
            let read = match pipe.read(&mut buffer) {
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                read => read.unwrap_or(0),
            };
            let text = if read == 0 {
                decoder.finish()
            } else {
                decoder.push(&buffer[..read])
            };
            let plain = stripper.push(&text);
            let data = if self.ansi { text } else { plain.clone() };
            if !data.is_empty() {
                let mut state = self.lock();
                if state.finished {
                    return;
                }
                state.output.push(&data);
                state.screen.write(&data);
                let truncated = state.output.dropped_lines() > 0;
                drop(state);
                self.emit(&TerminalEvent::Data {
                    data,
                    plain_text: plain.replace('\r', ""),
                    truncated,
                });
            }
            if read == 0 {
                return;
            }
        }
    }

    fn emit(&self, event: &TerminalEvent) {
        for listener in self.listeners.all() {
            listener(event);
        }
    }

    pub(super) fn signal(&self, signal: KillSignal) {
        if !self.lock().finished {
            kill_process_tree(self.root, signal, cfg!(unix));
        }
    }

    pub(super) async fn finished_within(&self, limit: Duration) -> bool {
        let mut finished = self.finished.subscribe();
        timeout(limit, finished.wait_for(|&finished| finished))
            .await
            .is_ok()
    }

    pub(super) fn close(&self) {
        let pty = self.pty().take();
        drop(pty);
    }

    pub(super) fn pty(&self) -> MutexGuard<'_, Option<Pty>> {
        self.pty.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
