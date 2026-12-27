//! Background commands.

mod run;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::BoxFuture;
use fl_base::time::now_ms;
use fl_events::job::JobStatus;
use fl_ports::{
    Job, JobOptions, JobSnapshot, JobWait, KillSignal, OutputFile, OutputGuard, ProtectText,
    Subscription, TerminalSettings, TextSink,
};
use tokio::sync::watch;
use tokio::time::timeout;

use super::job_log::JobLog;
use super::listeners::Listeners;
use crate::os_sandbox::Unmade;
use crate::process::{DRAIN, ProcessExit, ResourceMonitor};

const STOP_GRACE: Duration = Duration::from_millis(200);

type FinishedListener = Box<dyn FnOnce(JobSnapshot) + Send + Sync>;

/// A command in the background with the end of its output.
pub(super) struct TerminalJob(Arc<Shared>);

struct Shared {
    id: String,
    command: String,
    cwd: PathBuf,
    persistent: bool,
    timeout: Option<Duration>,
    default_wait: Duration,
    ansi: bool,
    /// The log is held back until the guard has seen all of it.
    guarded: bool,
    protect: Option<ProtectText>,
    on_output: Option<TextSink>,
    full_output: Option<Arc<dyn OutputFile>>,
    /// The protected places a confined command may make all the same.
    unmade: Option<Unmade>,
    started_at: i64,
    state: Mutex<State>,
    finished: watch::Sender<bool>,
    listeners: Listeners<FinishedListener>,
}

struct State {
    status: JobStatus,
    root: Option<u32>,
    finished_at: Option<i64>,
    exit: ProcessExit,
    ended_by: Option<EndedBy>,
    error: Option<String>,
    log: JobLog,
    guard: Option<Box<dyn OutputGuard>>,
    monitor: Option<ResourceMonitor>,
    detached: bool,
}

#[derive(PartialEq)]
enum EndedBy {
    User,
    Timeout,
    Limit(String),
}

impl TerminalJob {
    /// Starts the command. When that fails the job is there and has failed.
    pub fn start(
        id: String,
        command: &str,
        options: JobOptions,
        settings: &TerminalSettings,
    ) -> Self {
        let shared = Arc::new(Shared {
            id,
            command: command.to_owned(),
            cwd: options.cwd,
            persistent: options.persistent || settings.default_persistent,
            timeout: options.timeout.unwrap_or(settings.job_timeout),
            default_wait: settings.job_wait,
            ansi: settings.ansi,
            guarded: options.output_guard.is_some(),
            protect: options.protect,
            on_output: options.on_output,
            full_output: options.full_output,
            unmade: options
                .sandbox
                .as_deref()
                .filter(|policy| policy.enabled)
                .map(Unmade::of),
            started_at: now_ms(),
            state: Mutex::new(State {
                status: JobStatus::Running,
                root: None,
                finished_at: None,
                exit: ProcessExit::default(),
                ended_by: None,
                error: None,
                log: JobLog::new(settings.max_log_bytes),
                guard: options.output_guard,
                monitor: None,
                detached: false,
            }),
            finished: watch::Sender::new(false),
            listeners: Listeners::new(),
        });
        match shared.spawn(&options.env, options.sandbox.as_deref(), settings) {
            Ok((child, root)) => {
                shared.watch_limits(root, settings);
                let job = shared.clone();
                fl_base::task::spawn("background job", Box::pin(job.run(child, root)));
            }
            Err(error) => shared.finish(|state| {
                state.status = JobStatus::Failed;
                state.error = Some(error.message);
            }),
        }
        Self(shared)
    }

    pub fn persistent(&self) -> bool {
        self.0.persistent
    }

    /// Leaves the command to itself: nothing limits it or hears of its end any more.
    pub fn detach(&self) {
        let mut state = self.0.lock();
        state.detached = true;
        let monitor = state.monitor.take();
        drop(state);
        drop(monitor);
        drop(self.0.listeners.take());
    }
}

impl Shared {
    async fn finished_within(&self, limit: Duration) -> bool {
        let mut finished = self.finished.subscribe();
        timeout(limit, finished.wait_for(|&finished| finished))
            .await
            .is_ok()
    }

    fn snapshot(&self) -> JobSnapshot {
        let state = self.lock();
        let log = if self.guarded && state.guard.is_some() {
            "[Protected background output is available when the job finishes.]"
        } else if self.guarded && state.log.dropped > 0 {
            "[Protected background output withheld because the log was truncated.]"
        } else {
            state.log.text()
        };
        let mut snapshot = JobSnapshot {
            id: self.id.clone(),
            command: self.command.clone(),
            cwd: self.cwd.to_string_lossy().into_owned(),
            status: state.status,
            pid: state.root,
            started_at: self.started_at,
            finished_at: state.finished_at,
            exit_code: state.exit.code,
            signal: state.exit.signal.clone(),
            timed_out: state.ended_by == Some(EndedBy::Timeout),
            persistent: self.persistent,
            log: log.to_owned(),
            log_bytes: state.log.text().len() as u64,
            dropped_bytes: state.log.dropped,
            truncated: state.log.dropped > 0,
            error: state.error.clone(),
        };
        drop(state);
        if let Some(protect) = &self.protect {
            // The first pass learns the secrets of every text, the second one finds their copies.
            for _ in 0..2 {
                for text in [&mut snapshot.command, &mut snapshot.cwd, &mut snapshot.log]
                    .into_iter()
                    .chain(&mut snapshot.error)
                {
                    *text = protect(text);
                }
            }
        }
        snapshot
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Job for TerminalJob {
    fn snapshot(&self) -> JobSnapshot {
        self.0.snapshot()
    }

    fn full_output(&self) -> Option<PathBuf> {
        self.0
            .full_output
            .as_ref()
            .map(|file| file.path().to_owned())
    }

    fn wait(&self, limit: Option<Duration>) -> BoxFuture<'static, JobWait> {
        let job = self.0.clone();
        Box::pin(async move {
            let finished = job.finished_within(limit.unwrap_or(job.default_wait)).await;
            JobWait {
                job: job.snapshot(),
                timed_out: !finished,
            }
        })
    }

    fn stop(&self) -> BoxFuture<'static, JobSnapshot> {
        let job = self.0.clone();
        // It goes on without the caller, so that a job which ignores the first signal ends too.
        let stopping = job.end(EndedBy::User, KillSignal::Terminate).then(|| {
            let job = job.clone();
            fl_base::task::spawn(
                "stop of a background job",
                Box::pin(async move {
                    if !job.finished_within(STOP_GRACE).await {
                        job.end(EndedBy::User, KillSignal::Kill);
                        job.finished_within(STOP_GRACE * 2 + DRAIN).await;
                    }
                }),
            )
        });
        Box::pin(async move {
            if let Some(stopping) = stopping {
                let _ = stopping.await;
            }
            job.snapshot()
        })
    }

    fn on_finished(&self, listener: FinishedListener) -> Subscription {
        let subscription = self.0.listeners.add(listener);
        // It may have ended just now, and then nobody else tells the listener.
        if *self.0.finished.borrow() {
            let late = self.0.listeners.take();
            for listener in late {
                listener(self.0.snapshot());
            }
        }
        subscription
    }
}
