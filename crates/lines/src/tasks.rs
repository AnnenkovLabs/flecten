//! The work a line gives to other chats.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fl_atlas::lines::{Book, LedgerKey, RunMode, Saving, TaskOperation, TaskRequest};
use fl_base::{Abort, BoxFuture, Error, Result, codes, paths, time};
use fl_ports::DaemonLink;
use fl_proto_services::lines::{LinesLine, LinesTask, LinesTaskState};
use fl_proto_services::server::ServerComputer;
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::approval_risk::{LiveApproval, StaysInside, inspect_approval};
use crate::lock;
use crate::project::{Project, REQUEST};
use crate::requests::Pending;
use crate::task_status::{Status, pending_of};
use crate::watches;

const QUEUE_FILE: &str = "queue.json";

/// A delegated task that has not started because its computer is offline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Queued {
    pub session_id: String,
    pub project: String,
    pub title: String,
    pub prompt: String,
    pub sandbox: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<RunMode>,
    pub thread_id: String,
    pub computer: String,
    pub created_at: String,
}

/// Told that the chat of a task got another id: project, old id and new id.
pub type Renamed = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

/// What the tasks of a line need from the runtime.
#[derive(Clone)]
pub struct TaskDeps {
    pub daemon: Arc<dyn DaemonLink>,
    /// The books of all lines, this one included. Never called while a book is locked.
    pub books: Arc<dyn Fn() -> Vec<Book> + Send + Sync>,
    pub renamed: Renamed,
    pub stays_inside: StaysInside,
}

/// Where a project is.
pub(crate) struct Place {
    pub path: String,
    /// The linked computer that shares it; `None` for this one.
    pub computer: Option<ServerComputer>,
}

/// Whether a line works in the project.
pub fn in_scope(line: &LinesLine, path: &str) -> bool {
    line.projects
        .as_ref()
        .is_none_or(|projects| projects.iter().any(|project| project == path))
}

/// The tasks of one line.
pub struct Tasks {
    pub(crate) book: Book,
    pub(crate) deps: TaskDeps,
    /// The profile that holds the home of Lines.
    pub(crate) profile: PathBuf,
    /// The home of Lines, which is no project.
    pub(crate) home: PathBuf,
    /// Waits for the computer of the project to come online, oldest first.
    pub(crate) queue: Mutex<Vec<Queued>>,
    /// Queued tasks that are being started now, by session id.
    pub(crate) starting: Mutex<HashSet<String>>,
}

fn parent(path: &Path) -> PathBuf {
    path.parent().unwrap_or(path).to_owned()
}

impl Tasks {
    /// The tasks of the line in `book`, with those that still wait to start.
    pub fn new(book: Book, deps: TaskDeps) -> Result<Self> {
        let (home, queue) = {
            let book = lock(&book);
            (parent(book.files.root()), book.files.read(QUEUE_FILE)?)
        };
        let queue = match queue {
            Some(rows) => fl_base::json::from_value(rows)
                .map_err(|error| Error::invalid(format!("{QUEUE_FILE}: {error}")))?,
            None => Vec::new(),
        };
        Ok(Self {
            profile: parent(&home),
            home,
            book,
            deps,
            queue: Mutex::new(queue),
            starting: Mutex::default(),
        })
    }

    pub(crate) fn save_queue(&self) -> Saving {
        let rows = json!(*lock(&self.queue));
        lock(&self.book).files.save(QUEUE_FILE, &rows)
    }

    /// Writes the tasks, and the queue with `keys`.
    pub(crate) async fn save_with_queue(&self, keys: &[LedgerKey]) -> Result<()> {
        let book = lock(&self.book).save(keys);
        let queue = self.save_queue();
        tokio::try_join!(book, queue)?;
        Ok(())
    }

    /// Fails unless the project is one of this line, and the session or sandbox no other line's.
    pub(crate) fn check(
        &self,
        project: &str,
        session_id: Option<&str>,
        sandbox_id: Option<&str>,
    ) -> Result<()> {
        let books = (self.deps.books)();
        if !in_scope(&lock(&self.book).line, project) {
            let names: Vec<_> = books
                .iter()
                .filter_map(|book| {
                    let line = &lock(book).line;
                    in_scope(line, project).then(|| line.name.clone())
                })
                .collect();
            let names = match names.is_empty() {
                true => "no line".to_owned(),
                false => names.join(", "),
            };
            return Err(Error::invalid(format!(
                "This project is not one of yours. It belongs to {names}."
            )));
        }
        let owns = |task: &LinesTask| {
            task.project == project
                && (session_id.is_some_and(|id| task.session_id == id)
                    || (sandbox_id.is_some() && task.sandbox_id.as_deref() == sandbox_id))
        };
        for book in books {
            let ledger = lock(&book);
            if ledger.tasks.iter().any(owns) {
                return match Arc::ptr_eq(&book, &self.book) {
                    true => Ok(()),
                    false => Err(Error::invalid(format!(
                        "This task was started by {}.",
                        ledger.line.name
                    ))),
                };
            }
        }
        Ok(())
    }

    /// Computers linked to this server and what they share; none on a daemon that is no server.
    pub(crate) async fn computers(&self, signal: &Abort) -> Result<Vec<ServerComputer>> {
        #[derive(Deserialize)]
        struct Reply {
            computers: Vec<ServerComputer>,
        }
        let path = "/v1/server/computers".to_owned();
        let signal = signal.with_timeout(REQUEST);
        match self.deps.daemon.call("GET", path, None, signal).await {
            Ok(reply) => fl_base::json::from_value::<Reply>(reply)
                .map(|reply| reply.computers)
                .map_err(|error| Error::invalid(format!("Unexpected computers: {error}"))),
            Err(error) if error.code == codes::NOT_FOUND => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    /// A shared project of a computer keeps its own path; one of this computer gets its real path.
    pub(crate) async fn locate(&self, project: &str, signal: &Abort) -> Result<Place> {
        let computer = self.computers(signal).await?.into_iter().find(|computer| {
            computer
                .projects
                .iter()
                .any(|shared| shared.path == project)
        });
        let path = match &computer {
            Some(_) => project.to_owned(),
            None => paths::canonical_existing_path(Path::new(project))?
                .to_string_lossy()
                .into_owned(),
        };
        Ok(Place { path, computer })
    }

    pub(crate) async fn connect(&self, project: &str, signal: &Abort) -> Result<Project> {
        #[derive(Deserialize)]
        struct Opened {
            workspace: Workspace,
        }
        #[derive(Deserialize)]
        struct Workspace {
            id: String,
            cwd: String,
            #[serde(default)]
            lines: bool,
        }
        let daemon = self.deps.daemon.clone();
        if let Some(computer) = self.locate(project, signal).await?.computer {
            self.check(project, None, None)?;
            if !computer.online {
                return Err(Error::invalid(format!(
                    "Waiting for {} to come online.",
                    computer.name
                )));
            }
            return Ok(Project::computer(
                daemon,
                project.to_owned(),
                signal.clone(),
            ));
        }
        let body = json!({ "cwd": project, "projectless": false });
        let path = "/v1/workspaces".to_owned();
        let reply = daemon
            .call("POST", path, Some(body), signal.with_timeout(REQUEST))
            .await?;
        let Opened { workspace } = fl_base::json::from_value(reply)
            .map_err(|error| Error::invalid(format!("Unexpected workspace: {error}")))?;
        if workspace.lines {
            return Err(Error::invalid("Choose a project, not the Lines home."));
        }
        self.check(&workspace.cwd, None, None)?;
        Ok(Project::workspace(daemon, workspace.id, signal.clone()))
    }

    /// Stops every running task and all watches; tells what became of each task.
    pub async fn stop_all(&self, signal: &Abort) -> Result<String> {
        watches::pause(&self.book, false).await?;
        let active = |task: &&LinesTask| {
            matches!(
                task.state,
                LinesTaskState::Running
                    | LinesTaskState::WaitingAnswer
                    | LinesTaskState::WaitingApproval
            )
        };
        let running: Vec<_> = lock(&self.book)
            .tasks
            .iter()
            .filter(active)
            .cloned()
            .collect();
        let stops = running.into_iter().map(|task| async move {
            let mut request = request(TaskOperation::Stop);
            request.project = Some(task.project);
            request.session_id = Some(task.session_id);
            match self.perform(request, signal, false).await {
                Ok(_) => format!("Stopped {}", task.title),
                Err(error) => {
                    format!("Could not stop {}: Error: {}", task.title, error.message)
                }
            }
        });
        let messages = join_all(stops).await;
        Ok(match messages.is_empty() {
            true => "No active tasks.".to_owned(),
            false => messages.join("\n"),
        })
    }

    /// The live approval of a task of this line.
    pub(crate) async fn assess(
        &self,
        task: &LinesTask,
        approval_id: &str,
        signal: &Abort,
    ) -> Result<LiveApproval> {
        let project = self.connect(&task.project, signal).await?;
        let live = inspect_approval(
            &project,
            &task.session_id,
            approval_id,
            task.sandbox_id.is_some(),
            &self.deps.stays_inside,
        );
        Ok(live.await)
    }

    /// What the tasks of this line really wait on, so the inbox survives a restart.
    pub(crate) async fn pending(&self, signal: &Abort) -> Vec<(LinesTask, Pending)> {
        let waits = |task: &&LinesTask| {
            matches!(
                task.state,
                LinesTaskState::WaitingApproval | LinesTaskState::WaitingAnswer
            )
        };
        let waiting: Vec<_> = lock(&self.book)
            .tasks
            .iter()
            .filter(waits)
            .cloned()
            .collect();
        let asked = waiting.into_iter().map(|task| async move {
            let project = self.connect(&task.project, signal).await?;
            let reply = project
                .send("status", json!({ "sessionId": task.session_id }))
                .await?;
            let requests = pending_of(&Status::parse(reply)?);
            Ok::<_, Error>(
                requests
                    .into_iter()
                    .map(|request| (task.clone(), request))
                    .collect::<Vec<_>>(),
            )
        });
        join_all(asked)
            .await
            .into_iter()
            .flatten()
            .flatten()
            .collect()
    }

    /// Changes a task of this line, if it still is one.
    pub(crate) fn change(
        &self,
        project: &str,
        session_id: &str,
        change: impl FnOnce(&mut LinesTask),
    ) {
        let mut book = lock(&self.book);
        let task = book
            .tasks
            .iter_mut()
            .find(|task| task.project == project && task.session_id == session_id);
        if let Some(task) = task {
            change(task);
            task.updated_at = time::now_iso();
        }
    }

    pub(crate) fn save_tasks(&self) -> BoxFuture<'static, Result<()>> {
        lock(&self.book).save(&[LedgerKey::Tasks])
    }
}

/// A request with nothing but its operation.
pub(crate) fn request(operation: TaskOperation) -> TaskRequest {
    TaskRequest {
        operation,
        project: None,
        session_id: None,
        sandbox_id: None,
        text: None,
        all: None,
        approval_id: None,
        question_id: None,
        answers: None,
        decision: None,
        feedback: None,
    }
}

/// A field of an answer as text.
pub(crate) fn field(reply: &fl_base::json::JsonObject, name: &str) -> Value {
    reply.get(name).cloned().unwrap_or_default()
}
