//! The `threads` tool: the ledger of what is open.

use std::sync::Arc;

use fl_atlas::lines::compact;
use fl_base::json::JsonObject;
use fl_base::{Error, Result, schema};
use fl_ports::{Tool, ToolSpec};
use fl_proto_services::lines::{LinesThread, LinesThreadStatus, LinesUndo};
use fl_proto_services::lines_acts::LinesAct;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{LineTool, arguments, text};
use crate::actions::{Shown, action};
use crate::greeting::open_threads;
use crate::line::Line;
use crate::lock;
use crate::needs::need_all;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    List,
    Get,
    Upsert,
    Close,
    HandOff,
}

/// Arguments of the tool.
#[derive(Deserialize)]
struct Args {
    operation: Operation,
    to: Option<String>,
    note: Option<String>,
    id: Option<String>,
    thread: Option<Value>,
    status: Option<LinesThreadStatus>,
    reason: Option<String>,
}

impl Args {
    fn check(&self) -> Result<()> {
        let (name, fields): (&str, &[&str]) = match self.operation {
            Operation::List => ("list", &[]),
            Operation::Get => ("get", &["id"]),
            Operation::Upsert => ("upsert", &["thread"]),
            Operation::Close => ("close", &["id", "status", "reason"]),
            Operation::HandOff => ("hand_off", &["id", "to", "note"]),
        };
        let text = |value: &Option<String>| value.as_ref().is_some_and(|text| !text.is_empty());
        let given = |field: &str| match field {
            "id" => text(&self.id),
            "to" => text(&self.to),
            "note" => text(&self.note),
            "reason" => text(&self.reason),
            "status" => self.status.is_some(),
            _ => self.thread.is_some(),
        };
        need_all(name, fields, &given)
    }
}

fn whole(thread: &LinesThread) -> String {
    let none = || "none".to_owned();
    let task = thread.task.as_ref().map_or_else(none, |task| {
        format!("project {}, sessionId {}", task.project, task.session_id)
    });
    [
        compact(std::slice::from_ref(thread)),
        thread.description.clone(),
        thread.notes.clone(),
        format!(
            "Source: {} {}",
            thread.source.reference, thread.source.quote
        ),
        format!("Due: {}", thread.due.clone().unwrap_or_else(none)),
        format!("Wake: {}", thread.wake_at.clone().unwrap_or_else(none)),
        format!("Task: {task}"),
        format!("Watch: {}", thread.watch_id.clone().unwrap_or_else(none)),
    ]
    .join("\n")
}

/// What `undo` needs to put the thread back.
fn undo(id: &str, previous: Option<&LinesThread>) -> LinesUndo {
    let mut data = json!({ "id": id });
    if let Some(previous) = previous {
        data["previous"] = json!(previous);
    }
    LinesUndo {
        op: "thread".to_owned(),
        data: Some(data),
    }
}

impl Line {
    async fn upsert_thread(&self, patch: Value) -> Result<String> {
        let (thread, previous, saving) = {
            let mut book = lock(&self.book);
            let id = patch["id"].as_str();
            let previous = book.threads.iter().find(|t| Some(t.id.as_str()) == id);
            let previous = previous.cloned();
            let person = book.current().is_some_and(|entry| !entry.background);
            let (thread, saving) = book.upsert(patch, person, true)?;
            (thread, previous, saving)
        };
        saving.await?;
        let (word, act) = match previous {
            Some(_) => ("Updated", LinesAct::ThreadUpdated),
            None => ("Created", LinesAct::ThreadCreated),
        };
        let title = &thread.title;
        let reason = format!("{word} thread: {title}");
        let undo = undo(&thread.id, previous.as_ref());
        action(&self.book, title, &reason, Some(undo), Shown::new(act)).await?;
        Ok(compact(std::slice::from_ref(&thread)))
    }

    async fn close_thread(
        &self,
        id: &str,
        status: LinesThreadStatus,
        reason: String,
    ) -> Result<()> {
        let (previous, saving) = {
            let mut book = lock(&self.book);
            let previous = book.thread(id)?.clone();
            (previous, book.close(id, status, &reason)?)
        };
        saving.await?;
        let shown = Shown {
            note: Some(reason.clone()),
            ..Shown::new(match status {
                LinesThreadStatus::Done => LinesAct::ThreadDone,
                _ => LinesAct::ThreadCancelled,
            })
        };
        let title = &previous.title;
        let line = format!("Closed {title}: {reason}");
        let undo = undo(id, Some(&previous));
        action(&self.book, title, &line, Some(undo), shown).await
    }

    async fn thread_operation(self: &Arc<Self>, args: Args) -> Result<String> {
        args.check()?;
        let id = args.id.unwrap_or_default();
        match args.operation {
            Operation::List => return Ok(open_threads(&lock(&self.book))),
            Operation::Upsert => {
                return self.upsert_thread(args.thread.unwrap_or_default()).await;
            }
            Operation::HandOff => {
                lock(&self.book).thread(&id)?;
                let (to, note) = (args.to.unwrap_or_default(), args.note.unwrap_or_default());
                self.hand_off(id, to, note).await?;
                return Ok("Handed over.".to_owned());
            }
            Operation::Close => {
                let status = args.status.filter(|status| {
                    use LinesThreadStatus::{Cancelled, Done};
                    matches!(status, Done | Cancelled)
                });
                let status = status.ok_or_else(|| Error::invalid("Use done or cancelled."))?;
                let reason = args.reason.unwrap_or_default();
                self.close_thread(&id, status, reason).await?;
            }
            Operation::Get => {}
        }
        Ok(whole(lock(&self.book).thread(&id)?))
    }
}

/// The advertised schema without the demand for `waitingOn`. The model is asked for it because
/// repair drops a null from an optional field, and here null means nobody.
fn without_waiting_on(parameters: &JsonObject) -> JsonObject {
    let mut schema = parameters.clone();
    let required = schema
        .get_mut("properties")
        .and_then(|properties| properties.pointer_mut("/thread/required"))
        .and_then(Value::as_array_mut);
    if let Some(required) = required {
        required.retain(|name| name != "waitingOn");
    }
    schema
}

pub(super) fn threads(line: &Arc<Line>) -> Result<Arc<dyn Tool>> {
    let spec = ToolSpec::parse(&schema!("tools/threads.json"))?;
    let line = line.clone();
    Ok(Arc::new(LineTool {
        accepts: Some(without_waiting_on(&spec.parameters)),
        ..LineTool::new(
            spec,
            Arc::new(move |args, _| {
                let line = line.clone();
                Box::pin(async move { line.thread_operation(arguments(args)?).await.map(text) })
            }),
        )
    }))
}
