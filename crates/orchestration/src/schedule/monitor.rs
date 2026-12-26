//! What a watching command prints, gathered into reports for its chat.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use fl_base::{task, utf16};
use fl_events::job::JobStatus;
use fl_ports::{Job, JobSnapshot, MonitorFeed, ProtectText, Subscription};
use tokio::runtime::Handle;

use super::Clock;

/// Lines this close together are one event.
pub(crate) const BATCH_MS: i64 = 2_000;
const MINUTE: i64 = 60_000;
const MAX_LINES_PER_MINUTE: usize = 100;
const MAX_REPORTS: usize = 20;
const REPORT_WINDOW: i64 = 10 * MINUTE;
const KEPT_LINES: usize = 100;
const LINE_CHARS: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MonitorReport {
    pub(crate) description: String,
    pub(crate) job: String,
    pub(crate) lines: Vec<String>,
    pub(crate) omitted: usize,
    /// Set on the last report of a monitor.
    pub(crate) ended: Option<String>,
}

/// Takes a monitor in once its job runs.
pub(crate) type Attached = Box<dyn Fn(Arc<Monitor>, &JobSnapshot) + Send + Sync>;

/// One watching command. It counts for its chat from `attach`.
pub(crate) struct Monitor {
    description: String,
    timeout_minutes: u32,
    clock: Clock,
    protect: Option<ProtectText>,
    attached: Attached,
    /// Output may arrive on a thread that has no runtime, and it can end the job.
    runtime: Handle,
    state: Mutex<State>,
    this: Weak<Monitor>,
}

#[derive(Default)]
struct State {
    job: Option<Arc<dyn Job>>,
    /// The id of the job, once attached.
    id: Option<String>,
    partial: String,
    lines: VecDeque<String>,
    omitted: usize,
    since: Option<i64>,
    recent: VecDeque<i64>,
    reports: VecDeque<i64>,
    ended: Option<String>,
    flooded: bool,
    /// Nothing more will ever be reported.
    closed: bool,
    end: Option<Subscription>,
}

impl State {
    fn line(&mut self, raw: &str, protect: Option<&ProtectText>, now: i64) {
        let plain = fl_text::strip_ansi(raw);
        let plain = plain.trim_end_matches(fl_base::strings::is_space);
        let line = protect.map_or_else(|| plain.to_owned(), |protect| protect(plain));
        let line = utf16::head(&line, LINE_CHARS);
        if line.is_empty() || self.flooded {
            return;
        }
        self.since.get_or_insert(now);
        self.lines.push_back(line.to_owned());
        if self.lines.len() > KEPT_LINES {
            self.lines.pop_front();
            self.omitted += 1;
        }
        note(&mut self.recent, now, MINUTE);
        if self.recent.len() > MAX_LINES_PER_MINUTE {
            self.flood(&format!(
                "more than {MAX_LINES_PER_MINUTE} lines in a minute"
            ));
        }
    }

    fn flood(&mut self, what: &str) {
        self.flooded = true;
        self.ended = Some(format!(
            "Flecten stopped this monitor: it produced {what}. Start a new one whose command prints only the lines worth acting on."
        ));
    }

    fn due(&self, now: i64) -> bool {
        let waited = self.since.is_some_and(|since| now - since >= BATCH_MS);
        !self.closed && (self.ended.is_some() || waited)
    }
}

/// Adds a moment and forgets those before the window.
fn note(moments: &mut VecDeque<i64>, now: i64, window: i64) {
    moments.retain(|at| *at > now - window);
    moments.push_back(now);
}

impl Monitor {
    pub(crate) fn new(
        description: &str,
        timeout_minutes: u32,
        clock: Clock,
        protect: Option<ProtectText>,
        attached: Attached,
    ) -> Arc<Self> {
        Arc::new_cyclic(|this| Self {
            description: description.to_owned(),
            timeout_minutes,
            clock,
            protect,
            attached,
            runtime: Handle::current(),
            state: Mutex::default(),
            this: this.clone(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn end_job(&self, job: Option<Arc<dyn Job>>) {
        if let Some(job) = job {
            let _runtime = self.runtime.enter();
            task::spawn(
                "monitor stop",
                Box::pin(async move {
                    job.stop().await;
                }),
            );
        }
    }

    fn finished(&self, job: &JobSnapshot) {
        let mut state = self.state();
        if state.closed || state.flooded {
            return;
        }
        // Stopped by the agent or the user: they know, so there is nothing to tell.
        if job.status == JobStatus::Stopped {
            state.closed = true;
            state.lines.clear();
            return;
        }
        let rest = std::mem::take(&mut state.partial);
        if !rest.is_empty() {
            state.line(&rest, self.protect.as_ref(), (self.clock)());
        }
        let ended = if job.timed_out {
            let minutes = self.timeout_minutes;
            format!("The monitor reached its limit of {minutes} minutes and was stopped.")
        } else {
            let code = job
                .exit_code
                .map_or("unknown".to_owned(), |code| code.to_string());
            format!("The command ended with exit code {code}. The monitor is over.")
        };
        state.ended.get_or_insert(ended);
    }

    /// Reports nothing more and ends the command.
    pub(crate) fn stop(&self) {
        let job = {
            let mut state = self.state();
            state.closed = true;
            state.lines.clear();
            state.job.clone()
        };
        self.end_job(job);
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.state().closed
    }

    pub(crate) fn due(&self, now: i64) -> bool {
        self.state().due(now)
    }

    /// What gathered since the last report, once it is due.
    pub(crate) fn take(&self, now: i64) -> Option<MonitorReport> {
        let mut state = self.state();
        if !state.due(now) {
            return None;
        }
        note(&mut state.reports, now, REPORT_WINDOW);
        let flooded = state.ended.is_none() && state.reports.len() >= MAX_REPORTS;
        if flooded {
            let minutes = REPORT_WINDOW / MINUTE;
            state.flood(&format!("{MAX_REPORTS} events in {minutes} minutes"));
        }
        state.since = None;
        state.closed = state.ended.is_some();
        let report = MonitorReport {
            description: self.description.clone(),
            job: state.id.clone().unwrap_or_else(|| "unknown".to_owned()),
            lines: std::mem::take(&mut state.lines).into(),
            omitted: std::mem::take(&mut state.omitted),
            ended: state.ended.clone(),
        };
        let job = state.job.clone().filter(|_| flooded);
        drop(state);
        self.end_job(job);
        Some(report)
    }
}

impl MonitorFeed for Monitor {
    fn output(&self, chunk: &str) {
        let mut state = self.state();
        if state.closed || state.flooded {
            return;
        }
        let text = std::mem::take(&mut state.partial) + chunk;
        let mut parts = text.split('\n');
        let rest = parts.next_back().unwrap_or_default();
        state.partial = utf16::head(rest, LINE_CHARS).to_owned();
        for part in parts {
            state.line(part, self.protect.as_ref(), (self.clock)());
        }
        let job = state.job.clone().filter(|_| state.flooded);
        drop(state);
        self.end_job(job);
    }

    fn attach(&self, job: Arc<dyn Job>) {
        let snapshot = job.snapshot();
        if let Some(this) = self.this.upgrade() {
            (self.attached)(this, &snapshot);
        }
        let flooded = {
            let mut state = self.state();
            state.id = Some(snapshot.id);
            state.job = Some(Arc::clone(&job));
            state.flooded
        };
        if flooded {
            self.end_job(Some(Arc::clone(&job)));
        }
        let this = self.this.clone();
        // A job that has ended calls at once, so nothing may be locked here.
        let end = job.on_finished(Box::new(move |snapshot| {
            if let Some(monitor) = this.upgrade() {
                monitor.finished(&snapshot);
            }
        }));
        self.state().end = Some(end);
    }
}
