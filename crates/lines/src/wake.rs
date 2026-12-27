//! Events that wake a line, and the check whether they are worth it.

use std::sync::Arc;

use fl_atlas::lines::{DAY, Journal, LedgerKey, Owed, render};
use fl_base::{BoxFuture, Result, prompt, time, utf16};
use fl_proto_services::lines::{LinesDecision, LinesJournalKind, LinesTaskState, LinesTrust};
use fl_proto_services::lines_acts::LinesAct;
use indexmap::IndexMap;
use serde::Deserialize;

use crate::gate::{Event, check_gate};
use crate::line::{EXCERPT, Line, internal_run};
use crate::lock;
use crate::requests::Pending;

/// A plain sentence on what a command that waits for approval does.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Explained {
    pub call_id: String,
    pub text: String,
}

/// A wake from GitHub with a prompt of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GithubPrompt {
    Issue,
    Triage,
    Conflict,
}

/// Something that happened outside the chat of a line.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wake {
    pub kind: LinesJournalKind,
    pub pending: Option<Pending>,
    /// Id of a request that no longer waits.
    pub resolved: Option<String>,
    pub explained: Option<Explained>,
    /// The task's own title, for the person.
    pub title: Option<String>,
    pub source: String,
    pub thread_id: Option<String>,
    pub trust: LinesTrust,
    pub body: String,
    /// The same key wakes a line once a day.
    pub dedupe_key: String,
    pub project: Option<String>,
    pub session_id: Option<String>,
    pub state: Option<LinesTaskState>,
    pub reason: Option<String>,
    pub template: Option<GithubPrompt>,
    /// Fill the placeholders of `template` beyond the common ones.
    pub vars: Option<IndexMap<String, String>>,
    /// False skips the gate for an event that has no thread.
    pub gate: Option<bool>,
}

impl Wake {
    /// An event with nothing but what every one has.
    pub fn new(
        kind: LinesJournalKind,
        source: impl Into<String>,
        trust: LinesTrust,
        dedupe_key: String,
        body: String,
    ) -> Self {
        Self {
            kind,
            source: source.into(),
            trust,
            dedupe_key,
            body,
            pending: None,
            resolved: None,
            explained: None,
            title: None,
            thread_id: None,
            project: None,
            session_id: None,
            state: None,
            reason: None,
            template: None,
            vars: None,
            gate: None,
        }
    }
}

/// The task states that wake a line, as the person reads them in the activity.
fn task_act(state: LinesTaskState) -> Option<LinesAct> {
    match state {
        LinesTaskState::Finished => Some(LinesAct::TaskFinished),
        LinesTaskState::Failed => Some(LinesAct::TaskFailed),
        LinesTaskState::Interrupted => Some(LinesAct::TaskInterrupted),
        LinesTaskState::WaitingApproval | LinesTaskState::WaitingAnswer => {
            Some(LinesAct::TaskAsked)
        }
        _ => None,
    }
}

/// The open thread of an event as the prompt names it, with its date.
struct Thread {
    text: String,
    due: Option<String>,
}

impl Line {
    /// Wakes the line with an event, unless it already did today, is paused, or the gate says no.
    pub fn event(self: &Arc<Self>, wake: Wake) -> BoxFuture<'static, Result<()>> {
        self.woken(wake, None, None)
    }

    /// `event` for something that was due before, whose journal row may exist already.
    pub(crate) fn woken(
        self: &Arc<Self>,
        wake: Wake,
        due: Option<i64>,
        entry: Option<String>,
    ) -> BoxFuture<'static, Result<()>> {
        let line = self.clone();
        Box::pin(async move {
            let Some((id, thread)) = line.note(&wake, entry)? else {
                return Ok(());
            };
            let reason = {
                let mut book = lock(&line.book);
                book.entry_mut(&id).map(|entry| entry.entry.reason.clone())
            };
            let text = line.wake_prompt(&wake, &reason.unwrap_or_default(), thread.as_ref());
            let saving = {
                let mut book = lock(&line.book);
                if let Some(entry) = book.entry_mut(&id) {
                    entry.owed = Some(Owed {
                        prompt: text.clone(),
                        tries: 0,
                        at: None,
                    });
                }
                book.save(&[LedgerKey::Journal])
            };
            saving.await?;
            if !line.admit(&wake, &id, thread.is_some()).await? {
                return Ok(());
            }
            let Some(entry) = lock(&line.book).entry_mut(&id).map(|entry| entry.clone()) else {
                return Ok(());
            };
            line.run(&entry, internal_run(text), due).await.map(|_| ())
        })
    }

    /// Writes the event into the journal. Nothing when it came before.
    fn note(&self, wake: &Wake, entry: Option<String>) -> Result<Option<(String, Option<Thread>)>> {
        let mut book = lock(&self.book);
        let now = time::now_ms();
        let known = book.journal.iter().any(|entry| {
            entry.dedupe_key.as_deref() == Some(&wake.dedupe_key)
                && time::parse_iso(&entry.at).is_some_and(|at| now - at < DAY)
        });
        if known {
            return Ok(None);
        }
        let thread = book
            .open()
            .find(|thread| Some(&thread.id) == wake.thread_id.as_ref())
            .map(|thread| Thread {
                text: format!("- Thread: {} \"{}\"", thread.id, thread.title),
                due: thread.due.clone(),
            });
        let id = match entry {
            Some(id) => id,
            None => {
                let reason = wake.reason.as_deref().unwrap_or(wake.kind.as_str());
                let row =
                    Journal::new(wake.kind, wake.source.as_str(), reason, LinesDecision::Woke);
                book.entry(row)?.entry.id
            }
        };
        if let Some(entry) = book.entry_mut(&id) {
            entry.dedupe_key = Some(wake.dedupe_key.clone());
            entry.thread_id = wake.thread_id.clone();
            entry.entry.excerpt = Some(utf16::head(&wake.body, EXCERPT).to_owned());
            if let Some(state) = wake.state {
                entry.entry.act = task_act(state);
            }
            if wake.title.as_ref().is_some_and(|title| !title.is_empty()) {
                entry.entry.title = wake.title.clone();
            }
            if wake.state.is_some() || wake.kind == LinesJournalKind::Incident {
                entry.entry.project = wake.project.clone();
            }
            if wake.reason.as_deref() == Some("thread due") {
                entry.due = thread.as_ref().and_then(|thread| thread.due.clone());
            }
        }
        Ok(Some((id, thread)))
    }

    /// Whether the event may start a turn; the journal keeps the reason either way.
    async fn admit(self: &Arc<Self>, wake: &Wake, id: &str, has_thread: bool) -> Result<bool> {
        let mut skipped = self.paused().then(|| "paused".to_owned());
        let bypass =
            has_thread || wake.kind == LinesJournalKind::Reconcile || wake.gate == Some(false);
        let mut checked = None;
        if skipped.is_none() && !bypass {
            let source = {
                let mut book = lock(&self.book);
                book.entry_mut(id).map(|entry| entry.entry.source.clone())
            };
            let event = Event {
                kind: wake.kind,
                source: source.as_deref().unwrap_or(&wake.source),
                body: &wake.body,
            };
            let gate = check_gate(self, event).await;
            if !gate.act {
                skipped = Some(gate.reason.clone());
            }
            checked = Some(gate);
        }
        let saving = {
            let mut book = lock(&self.book);
            if let Some(entry) = book.entry_mut(id) {
                if let Some(gate) = checked {
                    if let Some(cost) = gate.cost {
                        let spent = entry.entry.cost_usd.unwrap_or_default();
                        entry.entry.cost_usd = Some(spent + cost);
                    }
                    entry.entry.gate_reason = Some(gate.reason);
                }
                if let Some(reason) = &skipped {
                    entry.entry.reason = reason.clone();
                    entry.entry.decision = LinesDecision::Skipped;
                    entry.owed = None;
                }
            }
            book.save(&[LedgerKey::Journal])
        };
        saving.await?;
        Ok(skipped.is_none())
    }

    fn wake_prompt(&self, wake: &Wake, reason: &str, thread: Option<&Thread>) -> String {
        let now = time::local_date_time(time::now_ms());
        if wake.kind == LinesJournalKind::Stale {
            return render(
                &prompt!("lines/stale.md"),
                &[("time", &now), ("threads", &wake.body)],
            );
        }
        let template = match wake.template {
            Some(GithubPrompt::Issue) => prompt!("lines/github-issue.md"),
            Some(GithubPrompt::Triage) => prompt!("lines/github-triage.md"),
            Some(GithubPrompt::Conflict) => prompt!("lines/github-conflict.md"),
            None => prompt!("lines/wake.md"),
        };
        let presence = self.home.presence().describe();
        let mut values = vec![
            ("reason", wake.reason.as_deref().unwrap_or(reason)),
            ("from", wake.source.as_str()),
            ("trust", wake.trust.as_str()),
            ("time", now.as_str()),
            ("presence", presence.as_str()),
            ("thread", thread.map_or("", |thread| thread.text.as_str())),
            ("body", wake.body.as_str()),
        ];
        let vars = wake.vars.iter().flatten();
        values.extend(vars.map(|(name, value)| (name.as_str(), value.as_str())));
        render(&template, &values)
    }
}
