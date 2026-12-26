//! Starting a task in a project.

use std::sync::Arc;

use fl_atlas::lines::{Delegate, LedgerKey, identifier, person_messages, with_code_rules};
use fl_base::{Abort, BoxFuture, Error, Result, hash, time, utf16};
use fl_proto_services::lines::{LinesTask, LinesTaskState};
use serde::Serialize;
use serde_json::{Value, json};

use crate::lock;
use crate::task_sandbox::{FinishedSandbox, create_sandbox, finished_sandbox};
use crate::tasks::{Place, Queued, Tasks};

const THREAD_ID_MAX: usize = 80;
const BRIEF_SHOWN: usize = 400;

/// A task that was given out, as the model reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Delegated {
    pub project: String,
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandbox_id: Option<String>,
    pub thread_id: String,
    /// `queued` for a task that waits for its computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// What is known before the chat of the task exists.
struct Draft {
    args: Delegate,
    project: String,
    prompt: String,
    thread_id: String,
}

impl Draft {
    /// The person reads the description of a thread; the brief is written for the task.
    fn thread(&self, session_id: &str, notes: &str) -> Value {
        let brief = utf16::head(&self.args.brief, BRIEF_SHOWN);
        let notes: Vec<_> = [brief, notes]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect();
        json!({
            "id": self.thread_id,
            "title": self.args.title,
            "description": "",
            "notes": notes.join("\n\n"),
            "waitingOn": "lines",
            "status": "in_progress",
            "task": { "project": self.project, "sessionId": session_id },
            "source": {
                "kind": "task",
                "ref": format!("{}/{session_id}", self.project),
                "quote": self.args.title,
            },
        })
    }

    fn task(&self, session_id: &str, state: LinesTaskState) -> LinesTask {
        let now = time::now_iso();
        LinesTask {
            session_id: session_id.to_owned(),
            project: self.project.clone(),
            title: self.args.title.clone(),
            sandbox_id: None,
            state,
            thread_id: Some(self.thread_id.clone()),
            started_at: now.clone(),
            updated_at: now,
        }
    }
}

impl Tasks {
    /// Starts a task, or queues it while its computer is offline. `base` is the commit its sandbox
    /// is cut from; the model never sets it.
    pub fn delegate<'a>(
        self: &'a Arc<Self>,
        args: Delegate,
        signal: &'a Abort,
        base: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Delegated>> {
        Box::pin(async move {
            self.check(&args.project, None, None)?;
            let Place { path, computer } = self.locate(&args.project, signal).await?;
            self.check(&path, None, None)?;
            let (draft, files) = {
                let book = lock(&self.book);
                let attached = args.attach.as_deref().unwrap_or_default();
                let person = person_messages(&book.journal, attached)?;
                let brief = format!("{}{}", args.brief, person.said);
                let known: Vec<_> = book.threads.iter().map(|t| t.id.as_str()).collect();
                let draft = Draft {
                    prompt: with_code_rules(&book.line, &brief),
                    thread_id: identifier(&args.title, &known, THREAD_ID_MAX),
                    project: path,
                    args,
                };
                (draft, person.files)
            };
            match computer {
                Some(computer) if !computer.online => self.enqueue(draft, computer.name).await,
                // ponytail: files stay on this computer, a task on another one gets the text only.
                // Upload them when that matters.
                Some(_) => self.launch(draft, Vec::new(), signal, base).await,
                None => self.launch(draft, files, signal, base).await,
            }
        })
    }

    /// Adds the task with its thread and queues both writes.
    async fn note(&self, draft: &Draft, task: LinesTask, notes: &str) -> Result<()> {
        let (thread, tasks) = {
            let mut book = lock(&self.book);
            let person = book.current().is_some_and(|entry| !entry.background);
            let row = draft.thread(&task.session_id, notes);
            book.tasks.push(task);
            let (_, thread) = book.upsert(row, person, true)?;
            (thread, book.save(&[LedgerKey::Tasks]))
        };
        tokio::try_join!(thread, tasks)?;
        Ok(())
    }

    async fn enqueue(&self, draft: Draft, computer: String) -> Result<Delegated> {
        let reason = format!("Waiting for {computer} to come online");
        let session_id = format!("queued_{}", hash::uuid());
        lock(&self.queue).push(Queued {
            session_id: session_id.clone(),
            project: draft.project.clone(),
            title: draft.args.title.clone(),
            prompt: draft.prompt.clone(),
            sandbox: draft.args.sandbox,
            mode: draft.args.mode,
            thread_id: draft.thread_id.clone(),
            computer,
            created_at: time::now_iso(),
        });
        let task = draft.task(&session_id, LinesTaskState::Queued);
        let queue = self.save_queue();
        let notes = format!("{reason}.");
        tokio::try_join!(self.note(&draft, task, &notes), queue)?;
        Ok(Delegated {
            project: draft.project,
            session_id,
            sandbox_id: None,
            thread_id: draft.thread_id,
            state: Some("queued".to_owned()),
            reason: Some(reason),
        })
    }

    async fn launch(
        self: &Arc<Self>,
        draft: Draft,
        files: Vec<String>,
        signal: &Abort,
        base: Option<&str>,
    ) -> Result<Delegated> {
        let project = self.connect(&draft.project, signal).await?;
        let created = match draft.args.sandbox {
            true => {
                Some(create_sandbox(self, &draft.project, &draft.args.title, base, signal).await?)
            }
            false => None,
        };
        let (sandbox_id, session_id) = match created {
            Some(created) => (Some(created.sandbox.id), created.session_id),
            None => (None, format!("s_{}", hash::uuid())),
        };
        let mut task = draft.task(&session_id, LinesTaskState::Running);
        task.sandbox_id = sandbox_id.clone();
        self.note(&draft, task, "").await?;
        let run = json!({
            "prompt": draft.prompt,
            "sessionId": session_id,
            "origin": "lines",
            "mode": draft.args.mode.map(|mode| mode.as_str()),
            "attachments": files,
        });
        if let Err(error) = project.send("run", run).await {
            self.change(&draft.project, &session_id, |task| {
                task.state = LinesTaskState::Failed;
            });
            self.save_tasks().await?;
            return Err(error);
        }
        Ok(Delegated {
            project: draft.project,
            session_id,
            sandbox_id,
            thread_id: draft.thread_id,
            state: None,
            reason: None,
        })
    }

    /// The sandbox of a finished task of this line, for publishing its work.
    pub fn sandbox<'a>(
        &'a self,
        project: &'a str,
        sandbox_id: &'a str,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<FinishedSandbox>> {
        Box::pin(finished_sandbox(self, project, sandbox_id, signal))
    }
}

impl Delegated {
    /// One `- name: value` row for each field.
    pub(crate) fn text(&self) -> Result<String> {
        let Value::Object(fields) = self.json()? else {
            return Err(Error::internal("A task is an object"));
        };
        let rows: Vec<_> = fields
            .iter()
            .map(|(name, value)| format!("- {name}: {}", value.as_str().unwrap_or_default()))
            .collect();
        Ok(rows.join("\n"))
    }

    pub(crate) fn json(&self) -> Result<Value> {
        serde_json::to_value(self).map_err(|error| Error::internal(error.to_string()))
    }
}
