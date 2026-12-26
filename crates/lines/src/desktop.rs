//! Flamewake, which works on the person's own screen.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, Error, Result};
use fl_events::ToolResult;
use fl_events::approval::PermissionAction;
use fl_ports::{Tool, ToolContext, ToolSpec};
use fl_proto_services::flamewake::{FlamewakeRunStatus, FlamewakeState};
use fl_proto_services::lines_acts::LinesAct;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{Shown, action};
use crate::ask_person::{Operation, ask_person};
use crate::line::Line;
use crate::lock;
use crate::tools::{arguments, line_tool};

const ROUTE: &str = "/v1/flamewake";
const LIMIT: Duration = Duration::from_secs(20);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    id: String,
    line_id: String,
    text: String,
}

/// The part of the last message of the engine that Lines shows.
#[derive(Deserialize)]
struct Tell {
    #[serde(rename = "type")]
    kind: String,
    state: Option<FlamewakeState>,
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct Status {
    status: FlamewakeRunStatus,
    state: Option<Tell>,
    tasks: Vec<Task>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Do,
    Status,
    Stop,
}

#[derive(Deserialize)]
struct Args {
    operation: Action,
    text: Option<String>,
    id: Option<String>,
}

impl Line {
    async fn flamewake(&self, signal: &Abort) -> Result<Status> {
        let daemon = &self.home.options.daemon;
        let signal = signal.with_timeout(LIMIT);
        let reply = daemon.call("GET", ROUTE.to_owned(), None, signal).await?;
        fl_base::json::from_value(reply)
            .map_err(|error| Error::invalid(format!("Unexpected answer of Flamewake: {error}")))
    }

    async fn work_on_screen(&self, text: String, context: ToolContext) -> Result<ToolResult> {
        let status = self.flamewake(&context.signal).await?.status;
        if !matches!(
            status,
            FlamewakeRunStatus::On | FlamewakeRunStatus::Starting
        ) {
            return Err(Error::invalid(
                "Flamewake is off. It can be switched on in Settings.",
            ));
        }
        let target = format!("Work on your screen: {text}");
        let (from, asked) = {
            let book = lock(&self.book);
            let asked = book.current().is_some_and(|entry| !entry.background);
            (book.line.name.clone(), asked)
        };
        let signal = context.signal.clone();
        if !asked {
            let operation = Operation {
                tool: "desktop",
                action: PermissionAction::Shell,
                target: target.clone(),
                risks: Vec::new(),
            };
            ask_person(context, operation).await?;
        }
        let body = json!({ "lineId": self.id, "from": from, "text": text });
        let path = format!("{ROUTE}/tasks");
        let daemon = &self.home.options.daemon;
        let reply = daemon.call("POST", path, Some(body), signal.with_timeout(LIMIT));
        let reply = reply.await?;
        let id = reply["id"].as_str();
        let id = id.ok_or_else(|| Error::invalid("Flamewake did not take the task."))?;
        let shown = Shown {
            note: Some(text),
            ..Shown::new(LinesAct::DesktopAsked)
        };
        action(&self.book, "Flamewake", &target, None, shown).await?;
        Ok(ToolResult {
            data: Some(json!({ "id": id })),
            ..ToolResult::ok(format!("Task id: {id}"))
        })
    }

    async fn desktop(&self, args: Args, context: ToolContext) -> Result<ToolResult> {
        if matches!(args.operation, Action::Do) {
            let text = args.text.filter(|text| !text.is_empty());
            let text = text.ok_or_else(|| Error::invalid("Give the task in text."))?;
            return self.work_on_screen(text, context).await;
        }
        let now = self.flamewake(&context.signal).await?;
        let own: Vec<_> = now.tasks.iter().filter(|t| t.line_id == self.id).collect();
        if matches!(args.operation, Action::Stop) {
            let task = own.iter().find(|task| Some(&task.id) == args.id.as_ref());
            let task = task.ok_or_else(|| Error::invalid("Unknown desktop task."))?;
            let path = format!("{ROUTE}/tasks/{}", task.id);
            let signal = context.signal.with_timeout(LIMIT);
            let daemon = &self.home.options.daemon;
            daemon.call("DELETE", path, None, signal).await?;
            return Ok(ToolResult::ok("Stop requested.".to_owned()));
        }
        let live = now.state.filter(|tell| tell.kind == "state");
        let activity = match live.and_then(|tell| Some((tell.state?, tell.text))) {
            Some((state, text)) => format!("{} {text}", state.as_str()).trim().to_owned(),
            None => now.status.as_str().to_owned(),
        };
        let tasks = own.iter().map(|task| format!("{}: {}", task.id, task.text));
        let lines: Vec<_> = std::iter::once(activity).chain(tasks).collect();
        Ok(ToolResult::ok(lines.join("\n")))
    }
}

/// The `desktop` tool, where this machine can have Flamewake.
pub(crate) async fn desktop_tool(line: &Arc<Line>) -> Result<Option<Arc<dyn Tool>>> {
    if !line.home.options.daemon.known() {
        return Ok(None);
    }
    // No answer keeps the tool and asks again next time.
    if line.desktop.get().is_none()
        && let Ok(now) = line.flamewake(&line.signal).await
    {
        let _ = line.desktop.set(now.status != FlamewakeRunStatus::Missing);
    }
    if line.desktop.get() == Some(&false) {
        return Ok(None);
    }
    let spec = ToolSpec::parse(&fl_base::schema!("tools/desktop.json"))?;
    let line = line.clone();
    Ok(Some(line_tool(
        spec,
        Arc::new(move |args: Value, context| {
            let line = line.clone();
            Box::pin(async move { line.desktop(arguments(args)?, context).await })
        }),
    )))
}
