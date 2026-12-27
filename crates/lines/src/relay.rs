//! What the daemon and the running tasks tell Lines.

use std::sync::Arc;
use std::time::Duration;

use fl_atlas::lines::Book;
use fl_base::{BoxFuture, Error, Result, time};
use fl_proto::task_progress::TaskProgress;
use fl_proto_services::lines::{
    LinesDevice, LinesJournalKind, LinesTask, LinesTaskState, LinesWhen,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::line::Line;
use crate::lock;
use crate::requests::{Approval, Pending};
use crate::runtime::LinesRuntime;
use crate::tasks::in_scope;
use crate::wake::Wake;

const ASSESS: Duration = Duration::from_secs(20);

#[derive(Deserialize)]
struct Active {
    device: LinesDevice,
    #[serde(default)]
    written: Value,
}

#[derive(Deserialize)]
struct Delivery {
    id: String,
    event: String,
    body: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    project: String,
    session_id: String,
    progress: Value,
}

fn read<T: DeserializeOwned>(raw: Value) -> Result<T> {
    fl_base::json::read(raw)
        .map_err(|error| Error::invalid(format!("Invalid message for Lines: {error}")))
}

fn owned(book: &Book, project: Option<&str>, session_id: Option<&str>) -> Option<LinesTask> {
    let (project, session_id) = (project?, session_id?);
    let book = lock(book);
    let mut tasks = book.tasks.iter();
    tasks
        .find(|task| task.project == project && task.session_id == session_id)
        .cloned()
}

/// The event a watch can wait for.
fn watched(wake: &Wake) -> Option<&'static str> {
    match (wake.kind, wake.state) {
        (LinesJournalKind::Incident, _) => Some("incident"),
        (_, Some(LinesTaskState::Finished)) => Some("task.finished"),
        (_, Some(LinesTaskState::Failed)) => Some("task.failed"),
        _ => None,
    }
}

impl LinesRuntime {
    /// Takes a message whose `kind` says what it is: activity of the person, a computer that came
    /// online, a GitHub delivery, progress of a task, or an event for a line.
    pub fn relay(self: &Arc<Self>, raw: Value) -> BoxFuture<'static, Result<()>> {
        let home = self.clone();
        Box::pin(async move {
            match raw["kind"].as_str().unwrap_or_default() {
                "activity" => {
                    let active: Active = read(raw)?;
                    home.activity(active.device, active.written == true).await
                }
                "link" => {
                    // A sandbox may take half an hour: the daemon's event must not wait for it.
                    if raw["online"] == true {
                        home.background(Box::pin(home.clone().start_queued()));
                    }
                    Ok(())
                }
                "github.delivery" => {
                    let delivery: Delivery = read(raw)?;
                    match home.github() {
                        Some(github) => {
                            let Delivery { id, event, body } = delivery;
                            github.deliver(&id, &event, &body).await
                        }
                        None => Ok(()),
                    }
                }
                "task.progress" => {
                    let task: Progress = read(raw)?;
                    let progress = TaskProgress::parse(task.progress)?;
                    match home.github() {
                        Some(github) => {
                            let (project, id) = (&task.project, &task.session_id);
                            github.update_progress(project, id, progress).await
                        }
                        None => Ok(()),
                    }
                }
                _ => home.wake(raw).await,
            }
        })
    }

    async fn wake(self: Arc<Self>, raw: Value) -> Result<()> {
        let line_id = raw["lineId"].as_str().map(str::to_owned);
        let wake: Wake = read(raw)?;
        if let Some(id) = line_id.filter(|_| wake.kind == LinesJournalKind::Task) {
            return self.find(&id)?.event(wake).await;
        }
        let (project, session_id) = (wake.project.as_deref(), wake.session_id.as_deref());
        let found = self.lines().into_iter().find_map(|line| {
            let task = owned(&line.book, project, session_id)?;
            Some((line, task))
        });
        match wake.kind {
            LinesJournalKind::Task => match found {
                Some((line, task)) => self.wake_for_task(line, task, wake).await,
                None => Ok(()),
            },
            LinesJournalKind::Incident => {
                let mut wake = wake;
                let line = match found {
                    Some((line, task)) => {
                        wake.thread_id = wake.thread_id.or(task.thread_id);
                        Some(line)
                    }
                    None => {
                        let project = wake.project.as_deref();
                        self.lines().into_iter().find(|line| {
                            let line = &lock(&line.book).line;
                            let mine = project.is_none_or(|p| p.is_empty() || in_scope(line, p));
                            line.incidents && mine
                        })
                    }
                };
                match line {
                    Some(line) => self.start_watches_and_wake(&line, wake).await,
                    None => Ok(()),
                }
            }
            _ => {
                let line = match found {
                    Some((line, _)) => line,
                    None => self.first()?,
                };
                self.start_watches_and_wake(&line, wake).await
            }
        }
    }

    async fn start_watches_and_wake(&self, line: &Arc<Line>, wake: Wake) -> Result<()> {
        if let Some(name) = watched(&wake) {
            line.start_watches_for(name, &wake.body);
        }
        line.event(wake).await
    }

    pub(crate) async fn wake_for_task(
        self: &Arc<Self>,
        line: Arc<Line>,
        task: LinesTask,
        mut wake: Wake,
    ) -> Result<()> {
        let session = task.session_id.as_str();
        if let Some(explained) = &wake.explained {
            let (call, text) = (&explained.call_id, &explained.text);
            self.inbox.explain(&line, session, call, text);
            return Ok(());
        }
        let asked = match &wake.pending {
            Some(Pending::Approval { approval }) => Some(approval.clone()),
            _ => None,
        };
        // A routine approval goes to the line itself; the person sees it only if the line does not
        // settle it.
        let routine = match &asked {
            Some(approval) => {
                let signal = line.signal.with_timeout(ASSESS);
                let live = line.tasks.assess(&task, &approval.id, &signal).await;
                live.is_ok_and(|live| !live.critical)
            }
            None => false,
        };
        if let Some(pending) = wake.pending.as_ref().filter(|_| !routine) {
            self.ask(&line, pending, &task);
        }
        if let Some(resolved) = &wake.resolved {
            self.inbox.clear(&line, session, Some(resolved));
        }
        let ended = matches!(
            wake.state,
            Some(
                LinesTaskState::Finished
                    | LinesTaskState::Failed
                    | LinesTaskState::Interrupted
                    | LinesTaskState::Stopped
            )
        );
        if ended {
            self.inbox.clear(&line, session, None);
        }
        if wake.resolved.is_some() && wake.state.is_none() {
            return Ok(());
        }
        wake.thread_id = task.thread_id.clone();
        wake.source = format!("{}: {}", task.project, task.title);
        wake.title = Some(task.title.clone());
        if let Some(state) = wake.state {
            line.tasks
                .change(&task.project, session, |task| task.state = state);
            line.tasks.save_tasks().await?;
            if matches!(state, LinesTaskState::Running | LinesTaskState::Stopped) {
                return Ok(());
            }
        }
        let woken = self.start_watches_and_wake(&line, wake).await;
        if let Some(approval) = asked.filter(|_| routine) {
            self.settle(&line, &task, approval).await;
        }
        woken
    }

    /// Puts a request before the person, with a notification for an approval.
    fn ask(&self, line: &Arc<Line>, pending: &Pending, task: &LinesTask) {
        self.inbox.add(line, pending, Some(task));
        if matches!(pending, Pending::Approval { .. }) {
            let name = lock(&line.book).line.name.clone();
            let text = format!("Waiting for your approval: {}", task.title);
            (self.options.push)(&line.id, &name, &text, true);
        }
    }

    /// A routine approval that the line left unanswered, being paused, failed or done, is the
    /// person's.
    async fn settle(&self, line: &Arc<Line>, task: &LinesTask, approval: Approval) {
        let (project, session) = (&task.project, &task.session_id);
        // It may have moved to another line meanwhile.
        let lines = self.lines();
        let owner = lines.iter().find_map(|line| {
            owned(&line.book, Some(project), Some(session)).map(|task| (line, task))
        });
        let Some((owner, task)) = owner else { return };
        let signal = line.signal.with_timeout(ASSESS);
        let live = owner.tasks.assess(&task, &approval.id, &signal).await;
        if live.map_or(true, |live| live.approval.is_some()) {
            self.ask(owner, &Pending::Approval { approval }, &task);
        }
    }
}

impl Line {
    /// Starts the enabled watches that wait for this event.
    pub(crate) fn start_watches_for(self: &Arc<Self>, name: &str, body: &str) {
        let waiting: Vec<_> = {
            let book = lock(&self.book);
            let waits =
                |when: &LinesWhen| matches!(when, LinesWhen::Event { event } if event == name);
            let watches = book.watches.iter();
            watches
                .filter(|watch| watch.enabled && waits(&watch.when))
                .cloned()
                .collect()
        };
        for watch in waiting {
            let run = self.start_watch(watch, time::now_ms(), Some(body.to_owned()));
            self.background(run);
        }
    }

    /// Whether any watch, also a paused one, waits for this event.
    pub(crate) fn waits_for(&self, name: &str) -> bool {
        lock(&self.book)
            .watches
            .iter()
            .any(|watch| matches!(&watch.when, LinesWhen::Event { event } if event == name))
    }
}
