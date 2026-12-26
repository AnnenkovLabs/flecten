//! Sandboxes of tasks: making, removing and finding one whose work can be published.

use std::sync::Arc;

use fl_base::{Abort, Error, Result, task};
use fl_proto_services::lines::LinesTaskState;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::lock;
use crate::project::Project;
use crate::tasks::{Tasks, field};

/// A new sandbox with the chat that works in it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Created {
    pub sandbox: SandboxId,
    pub session_id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SandboxId {
    pub id: String,
}

/// The sandbox of a finished task, as publishing needs it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishedSandbox {
    pub id: String,
    /// Folder of the worktree.
    pub path: String,
    pub branch: String,
    /// Commit the sandbox was cut from.
    pub base: String,
    /// Top folder of the checkout the sandbox belongs to.
    pub repo: String,
    /// Git folder of that checkout.
    pub common_dir: String,
}

async fn create(tasks: &Tasks, project: &str, args: Value) -> Result<(Project, Created)> {
    let project = tasks.connect(project, &Abort::new()).await?;
    let reply = project.send("sandboxes.create", args).await?;
    let created = fl_base::json::from_value(Value::Object(reply))
        .map_err(|error| Error::invalid(format!("Unexpected sandbox: {error}")))?;
    Ok((project, created))
}

/// Making a sandbox cannot be called off, so one that arrives after the wait ended is removed.
pub(crate) async fn create_sandbox(
    tasks: &Arc<Tasks>,
    project: &str,
    label: &str,
    base: Option<&str>,
    signal: &Abort,
) -> Result<Created> {
    let args = json!({ "label": label, "base": base });
    let (ready, mut made) = oneshot::channel();
    let (owner, project) = (tasks.clone(), project.to_owned());
    task::spawn(
        "lines.sandbox",
        Box::pin(async move {
            let made = create(&owner, &project, args).await;
            if let Err(Ok((project, created))) = ready.send(made) {
                remove_sandbox(&project, &created.sandbox.id).await;
            }
        }),
    );
    let made = tokio::select! {
        made = &mut made => made,
        reason = signal.cancelled() => {
            made.close();
            // It may have arrived in the same moment.
            if let Ok(Ok((project, created))) = made.try_recv() {
                remove_sandbox(&project, &created.sandbox.id).await;
            }
            return Err(reason);
        }
    };
    let (_, created) = made.map_err(|_| Error::internal("The sandbox was not made."))??;
    Ok(created)
}

/// Best effort: a linked computer keeps its own sandboxes and refuses this.
pub(crate) async fn remove_sandbox(project: &Project, id: &str) {
    let _ = project
        .send("sandboxes.remove", json!({ "id": id, "force": true }))
        .await;
}

/// The sandbox of a finished task of this line, on this computer. Running work is never published.
pub(crate) async fn finished_sandbox(
    tasks: &Tasks,
    project: &str,
    sandbox_id: &str,
    signal: &Abort,
) -> Result<FinishedSandbox> {
    let place = tasks.locate(project, signal).await?;
    tasks.check(&place.path, None, None)?;
    let finished = lock(&tasks.book)
        .tasks
        .iter()
        .find(|task| task.project == place.path && task.sandbox_id.as_deref() == Some(sandbox_id))
        .is_some_and(|task| {
            !matches!(
                task.state,
                LinesTaskState::Running
                    | LinesTaskState::Queued
                    | LinesTaskState::WaitingAnswer
                    | LinesTaskState::WaitingApproval
            )
        });
    if place.computer.is_some() || !finished {
        return Err(Error::invalid(
            "Only the sandbox of a finished task of yours, on this computer, can be published.",
        ));
    }
    let project = tasks.connect(&place.path, signal).await?;
    let reply = project.send("sandboxes.list", json!({})).await?;
    let sandboxes: Vec<FinishedSandbox> = fl_base::json::from_value(field(&reply, "sandboxes"))
        .map_err(|error| Error::invalid(format!("Unexpected sandboxes: {error}")))?;
    sandboxes
        .into_iter()
        .find(|sandbox| sandbox.id == sandbox_id)
        .ok_or_else(|| Error::invalid("The sandbox is gone."))
}
