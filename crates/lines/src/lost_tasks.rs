//! Tasks that were at work when Flecten ended and did not go on by themselves.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, Result, utf16};
use fl_proto_services::lines::{LinesJournalKind, LinesTask, LinesTaskState, LinesTrust};
use serde_json::{Value, json};

use crate::lock;
use crate::runtime::LinesRuntime;
use crate::task_status::{Status, last_message, pending_of};
use crate::tasks::{Tasks, field};
use crate::wake::Wake;

/// An interrupted chat may go on by itself soon after its project is opened.
const GOES_ON: Duration = Duration::from_secs(30);
const ASK: Duration = Duration::from_secs(60);
const LAST_MESSAGE: usize = 1500;

pub(crate) fn at_work(task: &LinesTask) -> bool {
    matches!(
        task.state,
        LinesTaskState::Running | LinesTaskState::WaitingApproval | LinesTaskState::WaitingAnswer
    )
}

/// How the last run in this journal ended.
fn ended(events: &[Value]) -> LinesTaskState {
    let last = events
        .iter()
        .rev()
        .find(|event| event["type"] == "session.finished" || event["type"] == "session.started");
    let Some(last) = last.filter(|event| event["type"] == "session.finished") else {
        return LinesTaskState::Interrupted;
    };
    match last["result"]["stopReason"].as_str() {
        Some("done" | "end") => LinesTaskState::Finished,
        Some("stopped") => LinesTaskState::Stopped,
        _ => LinesTaskState::Failed,
    }
}

impl Tasks {
    /// Whether nothing works on the task and nothing in it waits for an answer.
    async fn is_idle(&self, task: &LinesTask, signal: &Abort) -> Result<bool> {
        let project = self.connect(&task.project, signal).await?;
        let ask = json!({ "sessionId": task.session_id });
        let status = Status::parse(project.send("status", ask).await?)?;
        let worker = status.state.worker.as_ref();
        let running = status.state.running || worker.is_some_and(|worker| worker.running);
        Ok(!running && pending_of(&status).is_empty())
    }

    /// The end of a task that nobody told this line about.
    async fn lost(&self, task: &LinesTask, line: &Abort) -> Result<Option<Wake>> {
        if !self.is_idle(task, &line.with_timeout(ASK)).await? {
            return Ok(None);
        }
        line.sleep(GOES_ON).await?;
        let known = |other: &&LinesTask| {
            other.session_id == task.session_id && other.updated_at == task.updated_at
        };
        if !lock(&self.book).tasks.iter().any(|other| known(&other)) {
            return Ok(None);
        }
        let signal = line.with_timeout(ASK);
        if !self.is_idle(task, &signal).await? {
            return Ok(None);
        }
        let project = self.connect(&task.project, &signal).await?;
        let ask = json!({ "id": task.session_id });
        let events = field(&project.send("sessions.get", ask).await?, "events");
        let events = events.as_array().map(Vec::as_slice).unwrap_or_default();
        let state = ended(events);
        let mut wake = Wake::new(
            LinesJournalKind::Task,
            task.project.clone(),
            LinesTrust::Relay,
            format!("lost/{}/{}", task.session_id, task.updated_at),
            utf16::head(last_message(events), LAST_MESSAGE).to_owned(),
        );
        wake.project = Some(task.project.clone());
        wake.session_id = Some(task.session_id.clone());
        wake.state = Some(state);
        wake.reason = Some(state.as_str().to_owned());
        Ok(Some(wake))
    }
}

impl LinesRuntime {
    /// Tells every line about its tasks that ended with the last process.
    /// shortcut: a task on a computer that is offline now is asked about at the next start only;
    /// ask again when the computer connects if that turns out to matter.
    pub(crate) async fn find_lost_tasks(self: Arc<Self>) -> Result<()> {
        for line in self.lines() {
            let tasks: Vec<_> = {
                let book = lock(&line.book);
                book.tasks
                    .iter()
                    .filter(|task| at_work(task))
                    .cloned()
                    .collect()
            };
            for task in tasks {
                let (home, line) = (self.clone(), line.clone());
                self.background(Box::pin(async move {
                    // A project that cannot be opened now says nothing about its task.
                    match line.tasks.lost(&task, &line.signal).await {
                        Ok(Some(wake)) => home.wake_for_task(line, task, wake).await,
                        _ => Ok(()),
                    }
                }));
            }
        }
        Ok(())
    }
}
