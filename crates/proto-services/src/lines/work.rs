//! Threads, watches, tasks and the journal of a line.

use fl_proto::check::{ensure, join, len, opt_len, opt_number};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lines_acts::LinesAct;

str_enum!(LinesTrust { Principal = "principal", Peer = "peer", Relay = "relay" });
str_enum!(LinesThreadStatus {
    Todo = "todo", InProgress = "in_progress", Done = "done", Cancelled = "cancelled",
});
str_enum!(
    /// Who must move next. `lines` means Lines owes something.
    LinesWaitingOn { Person = "person", Lines = "lines", Other = "other" }
);
str_enum!(LinesSourceKind {
    Message = "message", Say = "say", Task = "task", Watch = "watch", Atlas = "atlas",
    Github = "github",
});

/// Where a thread came from; `quote` is copied verbatim from that source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesThreadSource {
    pub kind: LinesSourceKind,
    #[serde(rename = "ref")]
    pub reference: String,
    pub quote: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesThreadTask {
    pub project: String,
    pub session_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesThreadGithub {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_id: Option<i64>,
}

/// One open thread, stored in `<profile>/lines/<line id>/threads.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesThread {
    /// Stable readable id, lowercase words joined by hyphens.
    pub id: String,
    pub title: String,
    /// Written to the person: the inbox shows it as is while the thread waits on them.
    pub description: String,
    /// Working detail.
    #[serde(default)]
    pub notes: String,
    pub status: LinesThreadStatus,
    #[serde(deserialize_with = "Option::deserialize")]
    pub waiting_on: Option<LinesWaitingOn>,
    #[serde(default)]
    pub blocked: bool,
    #[serde(default)]
    pub blocked_by: Vec<String>,
    /// When it is owed, ISO local date or date-time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    /// A one-shot wake; cleared once it fires.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wake_at: Option<String>,
    pub source: LinesThreadSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<LinesThreadTask>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watch_id: Option<String>,
    /// The line that handed this thread over.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handed_from: Option<String>,
    /// The GitHub comment this thread keeps up to date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github: Option<LinesThreadGithub>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesEvery {
    pub minutes: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesDaily {
    /// Local `HH:MM`, or `rest_end`.
    pub time: String,
    pub days: Vec<u8>,
}

/// When a watch runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LinesWhen {
    Every {
        every: LinesEvery,
    },
    Daily {
        daily: LinesDaily,
    },
    /// `task.finished`, `task.failed`, `incident` or `plugin:<module>/<event>`.
    Event {
        event: String,
    },
}

/// A command run before the scout; non-zero exit skips the run. Only the window may set it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesCheck {
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u32>,
}

str_enum!(LinesWatchResult { Reported = "reported", Silent = "silent", Skipped = "skipped", Failed = "failed" });

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesWatch {
    pub id: String,
    pub title: String,
    pub instruction: String,
    /// What counts as worth reporting.
    pub news: String,
    /// When to stop watching, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    pub when: LinesWhen,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<LinesCheck>,
    /// Wait while the person is away or inside fixed quiet hours.
    #[serde(default = "yes")]
    pub respect_rest: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_result: Option<LinesWatchResult>,
    /// Consecutive runs without a report; stretches the interval.
    #[serde(default)]
    pub empty_runs: u64,
}

str_enum!(LinesTaskState {
    Queued = "queued", Running = "running", WaitingApproval = "waiting_approval",
    WaitingAnswer = "waiting_answer", Finished = "finished", Failed = "failed",
    Interrupted = "interrupted", Stopped = "stopped",
});

str_enum!(
    /// How a delegated task is to be done.
    LinesTaskMode { Standard = "standard", Sprint = "sprint", Deep = "deep" }
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesTask {
    pub session_id: String,
    pub project: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandbox_id: Option<String>,
    pub state: LinesTaskState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    pub started_at: String,
    pub updated_at: String,
}

str_enum!(LinesJournalKind {
    Message = "message", Task = "task", Incident = "incident", Watch = "watch",
    Thread = "thread", Digest = "digest", Stale = "stale", Reconcile = "reconcile",
    FirstRun = "first_run", Plugin = "plugin", Action = "action", Github = "github",
    Snooze = "snooze",
});
str_enum!(LinesDecision {
    Woke = "woke", Held = "held", Skipped = "skipped", Spoke = "spoke", Silent = "silent",
    Failed = "failed",
});

/// How to reverse the action an entry records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinesUndo {
    pub op: String,
    #[serde(
        default,
        deserialize_with = "fl_proto::check::some",
        skip_serializing_if = "Option::is_none"
    )]
    pub data: Option<Value>,
}

/// One background event and what became of it; the person sees this list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinesJournalEntry {
    pub id: String,
    pub at: String,
    pub kind: LinesJournalKind,
    /// Human-readable source, such as the watch title.
    pub source: String,
    pub decision: LinesDecision,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub act: Option<LinesAct>,
    /// What the entry is about, when `source` is not a name the person knows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Words for the person beside the act.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(serialize_with = "opt_number", skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// The `say` tool call that came out of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The gate's own reason, shown under "Why?".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate_reason: Option<String>,
    /// The start of what woke the line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo: Option<LinesUndo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undone: Option<bool>,
}

fn is_clock(time: &str) -> bool {
    let Some((hours, minutes)) = time.split_once(':') else {
        return false;
    };
    let two = |text: &str, below: u8| {
        text.len() == 2
            && text.bytes().all(|b| b.is_ascii_digit())
            && text.parse::<u8>().is_ok_and(|n| n < below)
    };
    two(hours, 24) && two(minutes, 60)
}

impl Validate for LinesThread {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 80, path, "id")?;
        len(&self.title, 1, 140, path, "title")?;
        len(&self.description, 0, 400, path, "description")?;
        len(&self.notes, 0, 6000, path, "notes")?;
        let source = join(path, "source");
        len(&self.source.reference, 0, 400, &source, "ref")?;
        len(&self.source.quote, 0, 1000, &source, "quote")
    }
}

impl Validate for LinesWhen {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            LinesWhen::Every { every } => {
                let ok = (5..=10_080).contains(&every.minutes);
                ensure(
                    ok,
                    path,
                    "every.minutes",
                    "Expected a number from 5 to 10080",
                )
            }
            LinesWhen::Daily { daily } => {
                let ok = daily.time == "rest_end" || is_clock(&daily.time);
                ensure(ok, path, "daily.time", "Invalid time")?;
                let days = !daily.days.is_empty() && daily.days.iter().all(|&day| day <= 6);
                ensure(days, path, "daily.days", "Expected days from 0 to 6")
            }
            LinesWhen::Event { event } => len(event, 1, 120, path, "event"),
        }
    }
}

impl Validate for LinesWatch {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.title, 1, 120, path, "title")?;
        len(&self.instruction, 1, 4000, path, "instruction")?;
        len(&self.news, 1, 1000, path, "news")?;
        opt_len(&self.until, 0, 500, path, "until")?;
        self.when.validate(&join(path, "when"))?;
        let Some(check) = &self.check else {
            return Ok(());
        };
        len(&check.command, 1, usize::MAX, path, "check.command")?;
        let timeout = check.timeout_seconds.is_none_or(|s| (1..=600).contains(&s));
        ensure(
            timeout,
            path,
            "check.timeoutSeconds",
            "Expected a number from 1 to 600",
        )
    }
}

impl Validate for LinesTask {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

impl Validate for LinesJournalEntry {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.reason, 0, 300, path, "reason")?;
        opt_len(&self.title, 0, 200, path, "title")?;
        opt_len(&self.note, 0, 300, path, "note")?;
        ensure(
            self.cost_usd.is_none_or(|cost| cost >= 0.0),
            path,
            "costUsd",
            "Expected a positive number",
        )?;
        opt_len(&self.gate_reason, 0, 300, path, "gateReason")?;
        opt_len(&self.excerpt, 0, 300, path, "excerpt")
    }
}

parsed!(
    LinesThread,
    LinesWhen,
    LinesWatch,
    LinesTask,
    LinesJournalEntry
);
