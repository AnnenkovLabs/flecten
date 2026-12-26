//! Lines, the slash commands and reporting a problem.

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::redact::redact;
use fl_base::{Abort, Error, Result, utf16};
use fl_events::ToolResult;
use fl_events::tool::UntrustedSource;
use fl_ports::{DaemonLines, Tool, ToolContext};
use fl_proto_services::lines::LinesState;
use fl_proto_services::server::{LinkStatus, ServerLinkState};
use serde::Deserialize;
use serde_json::{Value, json};

use super::app_info::settings;
use crate::app_tool::{fail, ok, tool};
use crate::host::AgentHost;

/// The composer's own commands; a test keeps the names equal to the interface's list.
pub const BUILTIN_SLASH: [(&str, &str); 11] = [
    ("new", "start a new chat"),
    ("model", "switch the model of the chat"),
    ("compact", "compact the context, optionally around a topic"),
    ("continue", "continue the current task"),
    ("find", "search the conversation"),
    ("terminal", "open the terminal"),
    ("permissions", "open the Access settings"),
    ("undo", "undo the last file change"),
    ("redo", "reapply the undone change"),
    ("rewind", "browse file checkpoints"),
    ("export", "save the chat as Markdown"),
];

const DAEMON_LIMIT: Duration = Duration::from_secs(20);

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(fields) => fields,
        _ => JsonObject::new(),
    }
}

/// Sends a command to the Lines home, which the background service runs beside this project.
async fn to_lines(host: &AgentHost, command: Value, signal: &Abort) -> Result<JsonObject> {
    let mut sent = object(command.clone());
    sent.insert("requestId".into(), fl_base::hash::uuid().into());
    let answered = tokio::time::timeout(
        DAEMON_LIMIT,
        host.ports.lines.at_daemon(sent, signal.clone()),
    );
    let answer = answered
        .await
        .map_err(|_| Error::invalid("The Flecten background service did not answer in time."))??;
    match answer {
        DaemonLines::NoService => Err(Error::invalid(
            "The Flecten background service is not running, so Lines is out of reach.",
        )),
        DaemonLines::Answer(answer) => {
            if answer.get("ok") == Some(&Value::Bool(true)) {
                return Ok(answer);
            }
            let error = answer.get("error").and_then(Value::as_str);
            Err(Error::invalid(
                error.unwrap_or("Lines refused the command."),
            ))
        }
        DaemonLines::NoHome => {
            let link: ServerLinkState = host.read("link.state", Value::Null, "state").await?;
            if link.status == LinkStatus::Online {
                return host.ports.lines.at_server(object(command)).await;
            }
            Err(Error::invalid(
                "Lines is not set up on this profile yet. The user opens it once with the Lines button in the sidebar.",
            ))
        }
    }
}

async fn lines_state(host: &AgentHost, signal: &Abort) -> Result<LinesState> {
    let reply = to_lines(host, json!({"type": "lines.state"}), signal).await?;
    let mut state = Value::Object(reply);
    // The envelope of the answer is not part of the state.
    if let Some(fields) = state.as_object_mut() {
        for key in ["ok", "type", "id", "requestId"] {
            fields.shift_remove(key);
        }
    }
    fl_base::json::from_value(state)
        .map_err(|error| Error::internal(format!("lines.state: {error}")))
}

#[derive(Deserialize)]
struct Nothing {}

#[derive(Deserialize)]
struct Send {
    line: String,
    message: String,
}

#[derive(Deserialize)]
struct Slash {
    name: String,
    source: String,
    description: Option<String>,
}

#[derive(Deserialize)]
struct Application {
    version: String,
    platform: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    app: Application,
    #[serde(default)]
    recent_errors: Vec<Value>,
}

#[derive(Deserialize)]
struct Diagnostics {
    path: String,
    report: Report,
}

async fn list_lines(host: Arc<AgentHost>, _: Nothing, context: ToolContext) -> Result<ToolResult> {
    let state = lines_state(&host, &context.signal).await?;
    let paused = if state.paused { " (all paused)" } else { "" };
    let mut lines = vec![format!(
        "# Lines{paused}, {} items wait for the user",
        state.inbox.len()
    )];
    lines.extend(state.lines.iter().map(|entry| {
        let activity = if entry.paused {
            "paused"
        } else {
            entry.activity.as_str()
        };
        let doing = entry
            .doing
            .as_deref()
            .filter(|doing| !doing.is_empty())
            .map(|doing| format!(", {doing}"))
            .unwrap_or_default();
        let projects = entry
            .line
            .projects
            .as_ref()
            .map_or_else(|| "all".to_owned(), |projects| projects.join(", "));
        let role = if entry.line.role.is_empty() {
            String::new()
        } else {
            format!(". Role: {}", utf16::head(&entry.line.role, 200))
        };
        format!(
            "- {} (id {}): {activity}{doing}. Projects: {projects}{role}",
            entry.line.name, entry.line.id
        )
    }));
    ok(redact(&lines.join("\n")))
}

async fn send(host: Arc<AgentHost>, args: Send, context: ToolContext) -> Result<ToolResult> {
    let state = lines_state(&host, &context.signal).await?;
    let found = state
        .lines
        .iter()
        .find(|entry| entry.line.id == args.line || entry.line.name == args.line);
    let Some(found) = found else {
        let names: Vec<_> = state
            .lines
            .iter()
            .map(|entry| entry.line.name.as_str())
            .collect();
        let names = names.join(", ");
        return fail(format!(
            "No line is called {}. Lines: {}.",
            args.line,
            if names.is_empty() { "none" } else { &names }
        ));
    };
    let info = settings(&host).await?.info;
    // The line reads this as a message from the person, so it says who wrote it.
    let text = format!(
        "From the agent of a chat in {}, sent for the user:\n\n{}",
        info.project, args.message
    );
    let command = json!({
        "type": "lines.send",
        "lineId": found.line.id,
        "text": text,
        "context": [],
        "origin": {"device": "desktop", "input": "text"},
    });
    to_lines(&host, command, &context.signal).await?;
    ok(format!(
        "Sent to {}. Its answer appears in Lines.",
        found.line.name
    ))
}

async fn slash(host: Arc<AgentHost>, _: Nothing, _: ToolContext) -> Result<ToolResult> {
    let commands: Vec<Slash> = host.read("commands.list", Value::Null, "commands").await?;
    let mut lines = vec!["# Built in".to_owned()];
    lines.extend(
        BUILTIN_SLASH
            .iter()
            .map(|(name, what)| format!("- /{name}: {what}")),
    );
    lines.push("# Commands and skills of this project and user".to_owned());
    if commands.is_empty() {
        lines.push("- none".to_owned());
    }
    lines.extend(commands.iter().map(|entry| {
        let about = entry
            .description
            .as_deref()
            .filter(|about| !about.is_empty())
            .map(|about| format!(": {}", utf16::head(about, 160)))
            .unwrap_or_default();
        format!("- /{} ({}){about}", entry.name, entry.source)
    }));
    ok(lines.join("\n"))
}

async fn report(host: Arc<AgentHost>, _: Nothing, _: ToolContext) -> Result<ToolResult> {
    let found: Diagnostics = host
        .read("diagnostics.export", Value::Null, "diagnostics")
        .await?;
    let Report { app, recent_errors } = found.report;
    ok(format!(
        "Diagnostics bundle saved to {}. It holds the app version ({}) and platform ({}), local paths, a summary of the providers without keys, the names and types of settings without their values, counters and {} recent redacted errors. Nothing was sent. The user reviews the file and attaches it to an issue at https://github.com/AnnenkovLabs/flecten/issues.",
        found.path,
        app.version,
        app.platform,
        recent_errors.len()
    ))
}

pub(super) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(host, fl_base::schema!("tools/lines_list.json"), list_lines)?
            .reads()
            .from(UntrustedSource::File, "Lines")
            .shared(),
        tool(
            host,
            fl_base::schema!("tools/lines_send_message.json"),
            send,
        )?
        .writes()
        .trim(&["message"])
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/list_slash_commands.json"),
            slash,
        )?
        .reads()
        .from(UntrustedSource::File, "commands and skills")
        .shared(),
        tool(host, fl_base::schema!("tools/report_problem.json"), report)?
            .writes()
            .shared(),
    ])
}
