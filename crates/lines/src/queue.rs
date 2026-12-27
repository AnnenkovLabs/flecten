//! Delegated tasks that wait for the computer of their project.

use std::sync::Arc;

use fl_atlas::lines::{LedgerKey, TaskOperation};
use fl_base::{Abort, BoxFuture, Error, Result, hash, utf16};
use fl_proto_services::lines::{
    LinesTask, LinesTaskState, LinesThread, LinesThreadStatus, LinesThreadTask,
};
use serde_json::json;

use crate::lock;
use crate::task_sandbox::{create_sandbox, remove_sandbox};
use crate::tasks::{Queued, Tasks};

const NOTES_MAX: usize = 6000;

fn add_note(thread: &mut LinesThread, note: &str) {
    let notes = format!("{}\n- {note}", thread.notes);
    thread.notes = utf16::tail(&notes, NOTES_MAX).to_owned();
}

/// How the start of a queued task ended without an error.
enum Start {
    Runs,
    /// It was stopped or handed to another line meanwhile.
    Gone,
}

impl Tasks {
    pub(crate) fn queued(&self, project: &str, session_id: Option<&str>) -> Option<Queued> {
        lock(&self.queue)
            .iter()
            .find(|item| item.project == project && Some(item.session_id.as_str()) == session_id)
            .cloned()
    }

    fn is_queued(&self, item: &Queued) -> bool {
        lock(&self.queue)
            .iter()
            .any(|other| other.session_id == item.session_id)
    }

    fn leave(&self, item: &Queued) {
        lock(&self.queue).retain(|other| other.session_id != item.session_id);
    }

    /// Takes the queued tasks with these sessions out of the queue, for another line.
    pub(crate) fn take_queued(&self, sessions: &[String]) -> Vec<Queued> {
        let mut queue = lock(&self.queue);
        let (taken, left) = std::mem::take(&mut *queue)
            .into_iter()
            .partition(|item| sessions.contains(&item.session_id));
        *queue = left;
        taken
    }

    /// Puts queued tasks of another line at the end of the queue.
    pub(crate) fn add_queued(&self, items: Vec<Queued>) {
        lock(&self.queue).extend(items);
    }

    /// A queued task has no session yet: it can be asked about and stopped, nothing else.
    pub(crate) async fn queued_operation(
        &self,
        item: &Queued,
        operation: TaskOperation,
    ) -> Result<String> {
        match operation {
            TaskOperation::Status => {
                return Ok(format!(
                    "Queued: Waiting for {} to come online.\nChanged files: 0",
                    item.computer
                ));
            }
            TaskOperation::Stop => {}
            _ => {
                return Err(Error::invalid("This task is queued and has not started."));
            }
        }
        self.leave(item);
        {
            let mut book = lock(&self.book);
            book.tasks.retain(|task| task.session_id != item.session_id);
            // The line may have closed or handed off the thread before.
            if book.thread(&item.thread_id).is_ok() {
                let status = LinesThreadStatus::Cancelled;
                drop(book.close(&item.thread_id, status, "Stopped before it started.")?);
            }
        }
        self.save_with_queue(&[LedgerKey::Tasks, LedgerKey::Threads, LedgerKey::Channels])
            .await?;
        Ok("Removed the queued task.".to_owned())
    }

    /// Starts the queued tasks whose computer is online, oldest first. A task stays queued until it
    /// runs, so a restart meanwhile loses nothing. Gives those that could not start, each with the
    /// reason.
    pub fn start_queued<'a>(
        self: &'a Arc<Self>,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<Vec<(LinesTask, String)>>> {
        Box::pin(async move {
            let mut failed = Vec::new();
            let waiting = lock(&self.queue).clone();
            if waiting.is_empty() {
                return Ok(failed);
            }
            let computers = self.computers(signal).await?;
            for item in waiting {
                let online = computers
                    .iter()
                    .find(|computer| computer.projects.iter().any(|p| p.path == item.project))
                    .is_some_and(|computer| computer.online);
                if !online
                    || !self.is_queued(&item)
                    || !lock(&self.starting).insert(item.session_id.clone())
                {
                    continue;
                }
                let session_id = item.session_id.clone();
                let (left, lost) = self.start_one(item, signal).await;
                lock(&self.starting).remove(&session_id);
                failed.extend(lost);
                if left {
                    self.save_with_queue(&[LedgerKey::Tasks, LedgerKey::Threads])
                        .await?;
                }
            }
            Ok(failed)
        })
    }

    /// Whether the task left the queue, and the task with the reason when it could not start.
    async fn start_one(
        self: &Arc<Self>,
        item: Queued,
        signal: &Abort,
    ) -> (bool, Option<(LinesTask, String)>) {
        // The task gets the id of its chat on the way.
        let mut session_id = item.session_id.clone();
        let error = match self.run_queued(&item, &mut session_id, signal).await {
            Ok(Start::Runs) => {
                self.leave(&item);
                return (true, None);
            }
            Ok(Start::Gone) => return (false, None),
            Err(error) => error,
        };
        let started = session_id != item.session_id;
        // The line is stopping: a task that has not started stays queued for the next start.
        if !self.is_queued(&item) || (signal.is_aborted() && !started) {
            return (false, None);
        }
        self.leave(&item);
        self.change(&item.project, &session_id, |task| {
            task.state = LinesTaskState::Failed;
        });
        let reason = format!("Could not start: Error: {}", error.message);
        let mut book = lock(&self.book);
        if let Some(thread) = book.threads.iter_mut().find(|t| t.id == item.thread_id) {
            add_note(thread, &reason);
        }
        let mut tasks = book.tasks.iter();
        let task = tasks
            .find(|task| task.project == item.project && task.session_id == session_id)
            .cloned();
        (true, task.map(|task| (task, reason)))
    }

    async fn run_queued(
        self: &Arc<Self>,
        item: &Queued,
        session_id: &mut String,
        signal: &Abort,
    ) -> Result<Start> {
        let project = self.connect(&item.project, signal).await?;
        let created = match item.sandbox {
            true => Some(create_sandbox(self, &item.project, &item.title, None, signal).await?),
            false => None,
        };
        if !self.is_queued(item) {
            if let Some(created) = &created {
                remove_sandbox(&project, &created.sandbox.id).await;
            }
            return Ok(Start::Gone);
        }
        let (sandbox, chat) = match created {
            Some(created) => (Some(created.sandbox.id), created.session_id),
            None => (None, format!("s_{}", hash::uuid())),
        };
        self.change(&item.project, &item.session_id, |task| {
            task.session_id = chat.clone();
            task.state = LinesTaskState::Running;
            if sandbox.is_some() {
                task.sandbox_id = sandbox;
            }
        });
        *session_id = chat;
        {
            let mut book = lock(&self.book);
            if let Some(thread) = book.threads.iter_mut().find(|t| t.id == item.thread_id) {
                thread.source.reference = format!("{}/{session_id}", item.project);
                thread.task = Some(LinesThreadTask {
                    project: item.project.clone(),
                    session_id: session_id.clone(),
                });
                add_note(
                    thread,
                    &format!("Started when {} came online.", item.computer),
                );
            }
        }
        // Before the run, so its first progress already finds the GitHub comment.
        (self.deps.renamed)(&item.project, &item.session_id, session_id);
        let mode = item.mode.map(|mode| mode.as_str());
        let run = json!({
            "prompt": item.prompt,
            "sessionId": session_id,
            "origin": "lines",
            "mode": mode,
        });
        project.send("run", run).await?;
        Ok(Start::Runs)
    }
}
