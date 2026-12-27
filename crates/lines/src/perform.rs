//! The operations of the `tasks` tool.

use fl_atlas::lines::{TaskDecision, TaskOperation, TaskRequest};
use fl_base::{Abort, BoxFuture, Error, Result, utf16};
use fl_proto_services::lines::{LinesTask, LinesTaskState, LinesUndo};
use fl_proto_services::lines_acts::LinesAct;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{Shown, action};
use crate::approval_risk::inspect_approval;
use crate::project::Project;
use crate::task_status::{Status, changed_files, last_message};
use crate::tasks::{Tasks, field};
use crate::{lock, require_fields};

const LAST_SHOWN: usize = 600;

fn name(operation: TaskOperation) -> &'static str {
    match operation {
        TaskOperation::Projects => "projects",
        TaskOperation::List => "list",
        TaskOperation::Unfinished => "unfinished",
        TaskOperation::Status => "status",
        TaskOperation::Steer => "steer",
        TaskOperation::Continue => "continue",
        TaskOperation::Stop => "stop",
        TaskOperation::Answer => "answer",
        TaskOperation::Approve => "approve",
        TaskOperation::Apply => "apply",
    }
}

/// What each operation cannot do without.
fn needs(operation: TaskOperation) -> &'static [&'static [&'static str]] {
    match operation {
        TaskOperation::Projects | TaskOperation::List | TaskOperation::Unfinished => &[],
        TaskOperation::Status | TaskOperation::Continue | TaskOperation::Stop => {
            &[&["project"], &["sessionId"]]
        }
        TaskOperation::Steer => &[&["project"], &["sessionId"], &["text"]],
        TaskOperation::Answer => &[&["project"], &["sessionId"], &["questionId"], &["answers"]],
        TaskOperation::Approve => &[&["project"], &["sessionId"], &["approvalId"], &["decision"]],
        TaskOperation::Apply => &[&["project"], &["sandboxId"]],
    }
}

fn given(request: &TaskRequest, field: &str) -> bool {
    let text = |value: &Option<String>| value.as_ref().is_some_and(|text| !text.is_empty());
    match field {
        "project" => text(&request.project),
        "sessionId" => text(&request.session_id),
        "sandboxId" => text(&request.sandbox_id),
        "text" => text(&request.text),
        "approvalId" => text(&request.approval_id),
        "questionId" => text(&request.question_id),
        "answers" => request.answers.is_some(),
        "decision" => request.decision.is_some(),
        _ => false,
    }
}

fn folder(path: &str) -> String {
    let name = std::path::Path::new(path).file_name();
    name.map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

async fn status(project: &Project, session_id: &str) -> Result<String> {
    let reply = project
        .send("status", json!({ "sessionId": session_id }))
        .await?;
    let status = Status::parse(reply)?;
    let reply = project
        .send("sessions.get", json!({ "id": session_id }))
        .await?;
    let events = field(&reply, "events");
    let events = events.as_array().map(Vec::as_slice).unwrap_or_default();
    let state = &status.state;
    let phase = state.phase.as_deref().or(state
        .session_state
        .as_ref()
        .map(|state| state.phase.as_str()));
    let worker = state.worker.as_ref();
    let running = state.running || worker.is_some_and(|worker| worker.running);
    let mut lines = vec![format!(
        "Phase: {}, running: {running}",
        phase.unwrap_or("unknown")
    )];
    for waits in status.waits() {
        lines.extend(waits.approvals.iter().map(|approval| {
            format!(
                "Approval {}: {} {} {}",
                approval.id, approval.tool, approval.target, approval.reason
            )
        }));
    }
    for question in status
        .waits()
        .flat_map(|waits| waits.questions.iter().flatten())
    {
        lines.extend(question.questions.iter().map(|item| {
            let options: Vec<_> = item.options.iter().map(|o| o.label.as_str()).collect();
            format!(
                "Question {} / {}: {} ({})",
                question.id,
                item.id,
                item.question,
                options.join(", ")
            )
        }));
    }
    let watchdog: Vec<_> = worker
        .iter()
        .flat_map(|worker| &worker.watchdog)
        .map(|alarm| format!("{} {}", alarm.kind, alarm.incident_id))
        .collect();
    lines.push(match watchdog.is_empty() {
        true => "Watchdog: clear".to_owned(),
        false => format!("Watchdog: {}", watchdog.join(", ")),
    });
    let last = utf16::head(last_message(events), LAST_SHOWN);
    lines.push(format!("Last message: {last}"));
    lines.push(format!("Changed files: {}", changed_files(events)));
    Ok(lines.join("\n"))
}

impl Tasks {
    /// Does one operation and tells the model what came of it. `person` is set when the person
    /// answers through the inbox.
    pub fn perform<'a>(
        &'a self,
        request: TaskRequest,
        signal: &'a Abort,
        person: bool,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(self.perform_now(request, signal, person))
    }

    async fn perform_now(
        &self,
        request: TaskRequest,
        signal: &Abort,
        person: bool,
    ) -> Result<String> {
        let operation = request.operation;
        if operation == TaskOperation::Stop && request.all == Some(true) {
            return self.stop_all(signal).await;
        }
        require_fields(
            name(operation),
            &|field| given(&request, field),
            needs(operation),
        )?;
        if matches!(
            operation,
            TaskOperation::Projects | TaskOperation::List | TaskOperation::Unfinished
        ) {
            return self
                .look(operation, request.project.as_deref(), signal)
                .await;
        }
        let project = request.project.as_deref().unwrap_or_default();
        self.check(project, None, None)?;
        let path = self.locate(project, signal).await?.path;
        self.check(&path, None, None)?;
        if operation != TaskOperation::Status {
            self.check(
                &path,
                request.session_id.as_deref(),
                request.sandbox_id.as_deref(),
            )?;
        }
        if let Some(item) = self.queued(&path, request.session_id.as_deref()) {
            return self.queued_operation(&item, operation).await;
        }
        let remote = self.connect(&path, signal).await?;
        if operation == TaskOperation::Apply {
            return self.apply(&remote, &path, &request).await;
        }
        let session_id = request.session_id.as_deref().unwrap_or_default();
        if operation == TaskOperation::Status {
            return status(&remote, session_id).await;
        }
        let task = lock(&self.book)
            .tasks
            .iter()
            .find(|task| task.project == path && task.session_id == session_id)
            .cloned();
        match operation {
            TaskOperation::Approve => {
                self.approve(&remote, &path, &request, task.as_ref(), person)
                    .await?;
            }
            _ => {
                let (kind, args) = command(&request, task.as_ref())?;
                remote.send(kind, args).await?;
            }
        }
        if task.is_some() {
            self.change(&path, session_id, |task| {
                task.state = match operation {
                    TaskOperation::Stop => LinesTaskState::Stopped,
                    _ => LinesTaskState::Running,
                };
            });
            self.save_tasks().await?;
        }
        Ok("Sent.".to_owned())
    }

    /// The person answers through the inbox. A line only answers its own tasks, and only routine
    /// approvals unless the person started this turn.
    async fn approve(
        &self,
        remote: &Project,
        path: &str,
        request: &TaskRequest,
        task: Option<&LinesTask>,
        person: bool,
    ) -> Result<()> {
        let session_id = request.session_id.as_deref().unwrap_or_default();
        let id = request.approval_id.as_deref().unwrap_or_default();
        let live = match person {
            true => None,
            false => {
                let sandboxed = task.is_some_and(|task| task.sandbox_id.is_some());
                let stays_inside = &self.deps.stays_inside;
                Some(inspect_approval(remote, session_id, id, sandboxed, stays_inside).await)
            }
        };
        if !person && task.is_none() {
            return Err(Error::invalid("This task was not started by this line."));
        }
        let asked = lock(&self.book)
            .current()
            .is_some_and(|entry| !entry.background);
        if live.as_ref().is_some_and(|live| live.critical) && !asked {
            return Err(Error::invalid(
                "This approval needs the person's decision. Ask them first.",
            ));
        }
        let decision = match request.decision {
            Some(TaskDecision::Deny) => "deny",
            _ => "allow_once",
        };
        let answer = json!({
            "sessionId": session_id,
            "id": id,
            "decision": decision,
            "feedback": request.feedback,
        });
        remote.send("approval.respond", answer).await?;
        let Some(approval) = live.and_then(|live| live.approval) else {
            return Ok(());
        };
        if decision == "deny" {
            return Ok(());
        }
        let shown = Shown {
            title: Some(task.map_or_else(|| folder(path), |task| task.title.clone())),
            note: Some(match approval.target.is_empty() {
                true => approval.tool.clone(),
                false => approval.target.clone(),
            }),
            project: Some(path.to_owned()),
            ..Shown::new(LinesAct::TaskApproved)
        };
        let reason = format!("Approved {} {}", approval.tool, approval.target);
        action(&self.book, path, &reason, None, shown).await
    }

    async fn apply(&self, remote: &Project, path: &str, request: &TaskRequest) -> Result<String> {
        #[derive(Deserialize)]
        struct Applied {
            applied: bool,
            detail: Option<String>,
            patch: Option<String>,
            repo: Option<String>,
        }
        let id = request.sandbox_id.as_deref().unwrap_or_default();
        let reply = remote
            .send("sandboxes.apply", json!({ "id": id, "includePatch": true }))
            .await?;
        let result: Applied = fl_base::json::from_value(field(&reply, "apply"))
            .map_err(|error| Error::invalid(format!("Unexpected answer: {error}")))?;
        if !result.applied {
            return Ok(result.detail.unwrap_or_else(|| "Not applied.".to_owned()));
        }
        let title = lock(&self.book)
            .tasks
            .iter()
            .find(|task| task.sandbox_id.as_deref() == Some(id))
            .map(|task| task.title.clone());
        let shown = Shown {
            title: Some(title.unwrap_or_else(|| folder(path))),
            project: Some(path.to_owned()),
            ..Shown::new(LinesAct::SandboxApplied)
        };
        let undo = LinesUndo {
            op: "apply".to_owned(),
            data: Some(json!({ "project": result.repo, "patch": result.patch })),
        };
        let reason = format!("Applied sandbox {id} in {path}");
        action(&self.book, path, &reason, Some(undo), shown).await?;
        Ok("Applied.".to_owned())
    }
}

/// The command for an operation that only passes something on.
fn command(request: &TaskRequest, task: Option<&LinesTask>) -> Result<(&'static str, Value)> {
    let session_id = &request.session_id;
    let text = request.text.as_deref().filter(|text| !text.is_empty());
    Ok(match request.operation {
        TaskOperation::Steer => (
            "steer",
            json!({ "sessionId": session_id, "text": text, "origin": "lines" }),
        ),
        TaskOperation::Continue => {
            let title = task
                .map(|task| task.title.as_str())
                .filter(|title| !title.is_empty());
            (
                "run",
                json!({
                    "sessionId": session_id,
                    "prompt": text.or(title).unwrap_or("Continue"),
                    "continuation": text.is_none(),
                    "origin": "lines",
                }),
            )
        }
        TaskOperation::Stop => ("stop", json!({ "sessionId": session_id, "mode": "force" })),
        TaskOperation::Answer => (
            "question.respond",
            json!({
                "sessionId": session_id,
                "id": request.question_id,
                "answers": request.answers,
            }),
        ),
        _ => return Err(Error::internal("The operation sends no command.")),
    })
}
