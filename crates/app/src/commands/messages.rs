//! Commands of one chat. Each names its session or goes to the one in front, so that a window can
//! stop, steer or approve a chat while another one runs.

use std::sync::Arc;

use fl_base::{Error, Result, utf16};
use fl_events::approval::ApprovalChoice;
use fl_events::command::{RestoreCommand, RestoreTarget, StopMode};
use fl_events::{Command, Event, RoutedCommand};
use fl_lines::Projection;
use fl_ports::{CommandInput, StampedEvent};
use fl_proto::compaction::CompactAction;
use fl_proto::question::QuestionAnswer;
use fl_proto::subagents::ChatPost;
use fl_proto::summary_interaction::SummaryInteraction;
use fl_session_host::HistoryPages;
use serde_json::{Value, json};

use super::project_state::json_of;
use super::{Commands, RunContext, Runtime, field};

const FEEDBACK_MAX: usize = 10_000;
const NOTE_MAX: usize = 4_000;
const FOCUS_MAX: usize = 2_000;
const ANSWERS_MAX: usize = 6;

async fn call(rt: &Runtime, input: &CommandInput, command: Command) -> Result<Value> {
    let session_id = input.optional_id("sessionId")?.map(str::to_owned);
    let command = RoutedCommand {
        session_id,
        command,
    };
    Ok(json_of(rt.app.pool.send(command).await?))
}

/// Sends a command and answers with the state of the chat after it.
pub(super) async fn send(rt: &Runtime, input: &CommandInput, command: Command) -> Result<Value> {
    let is_approval = matches!(command, Command::ApprovalRespond { .. });
    let result = call(rt, input, command).await?;
    let mut reply = answer("result", result.clone());
    reply["state"] = call(rt, input, Command::Status).await?;
    if is_approval && !result.is_null() {
        reply["approval"] = result;
    }
    Ok(reply)
}

/// The result of a chat under its name. A chat that has nothing to say answers without the field.
fn answer(key: &str, result: Value) -> Value {
    if result.is_null() {
        return json!({});
    }
    json!({ key: result })
}

fn id(input: &CommandInput) -> Result<String> {
    input.required("id").map(str::to_owned)
}

/// Text with a limit; `None` when it is absent.
fn bounded(input: &CommandInput, key: &str, max: usize) -> Result<Option<String>> {
    match input.get(key) {
        None => Ok(None),
        Some(Value::String(text)) if utf16::len(text) <= max => Ok(Some(text.clone())),
        Some(_) => Err(Error::invalid(format!(
            "{key} must be a string up to {max} characters"
        ))),
    }
}

/// The result when it is an object, else what stands for nothing.
fn object_or(result: Value, nothing: Value) -> Value {
    if result.is_object() { result } else { nothing }
}

async fn stop(rt: Arc<Runtime>, input: CommandInput) -> Result<Value> {
    let mode = match input.get("mode").map(Value::as_str) {
        None => None,
        Some(Some("graceful")) => Some(StopMode::Graceful),
        Some(Some("force")) => Some(StopMode::Force),
        Some(_) => return Err(Error::invalid("invalid stop mode")),
    };
    let worker_only = match input.get("target").map(Value::as_str) {
        None => false,
        Some(Some("worker")) => true,
        Some(_) => return Err(Error::invalid("invalid stop target")),
    };
    let named = input.optional_id("sessionId")?.map(str::to_owned);
    if let Some(session_id) = named.or_else(|| rt.app.pool.focused()) {
        if let Some(source) = &rt.app.source {
            source.pulls.request_stop(&session_id, worker_only);
        }
        if let Some(led) = rt.app.led.clone().filter(|_| !worker_only) {
            let failed = rt.run_failed.clone();
            fl_base::task::spawn(
                "stop led chats",
                Box::pin(async move {
                    if let Err(error) = led.stop_led(&session_id).await {
                        let session_id = Some(session_id);
                        failed(
                            error,
                            RunContext {
                                session_id,
                                client_id: None,
                            },
                        );
                    }
                }),
            );
        }
    }
    send(&rt, &input, Command::Stop { mode, worker_only }).await
}

fn approvals(commands: &mut Commands) {
    fn ids(input: &CommandInput) -> Result<Vec<String>> {
        let ids = input.strings("ids");
        if ids.is_empty() {
            return Err(Error::invalid("ids are required"));
        }
        Ok(ids)
    }
    commands.on("approval.respond", |rt, input| async move {
        let decision: Option<ApprovalChoice> = field(&input, "decision").ok().flatten();
        let command = Command::ApprovalRespond {
            decision: decision.ok_or_else(|| Error::invalid("invalid approval decision"))?,
            feedback: bounded(&input, "feedback", FEEDBACK_MAX)?,
            id: id(&input)?,
        };
        send(&rt, &input, command).await
    });
    commands.on("approval.allowAll", |rt, input| async move {
        let ids = ids(&input)?;
        send(&rt, &input, Command::ApprovalAllowAll { ids }).await
    });
    commands.on("approval.denyAll", |rt, input| async move {
        let ids = ids(&input)?;
        send(&rt, &input, Command::ApprovalDenyAll { ids }).await
    });
}

fn questions(commands: &mut Commands) {
    commands.on("question.respond", |rt, input| async move {
        let answers: Vec<QuestionAnswer> = field(&input, "answers")?.unwrap_or_default();
        if answers.len() > ANSWERS_MAX {
            return Err(Error::invalid(format!("answers: at most {ANSWERS_MAX}")));
        }
        let command = Command::QuestionRespond {
            answers,
            note: bounded(&input, "note", NOTE_MAX)?,
            id: id(&input)?,
            actor: None,
            orchestrator: None,
        };
        send(&rt, &input, command).await
    });
    commands.on("question.dismiss", |rt, input| async move {
        let note = bounded(&input, "note", NOTE_MAX)?;
        let id = id(&input)?;
        send(&rt, &input, Command::QuestionDismiss { id, note }).await
    });
}

fn checkpoints(commands: &mut Commands) {
    commands.on("checkpoint.list", |rt, input| async move {
        let list = call(&rt, &input, Command::CheckpointList).await?;
        Ok(json!({ "checkpoints": if list.is_null() { json!([]) } else { list } }))
    });
    commands.on("checkpoint.diff", |rt, input| async move {
        let id = id(&input)?;
        let diff = call(&rt, &input, Command::CheckpointDiff { id }).await?;
        Ok(answer("diff", diff))
    });
    commands.on("checkpoint.restore", |rt, input| async move {
        let paths = input.strings("paths");
        let target = match input.get("target").and_then(Value::as_str) {
            Some("before") => Some(RestoreTarget::Before),
            Some("after") => Some(RestoreTarget::After),
            _ => None,
        };
        let is_current = input.flag("currentTaskOnly")?;
        let command = RestoreCommand {
            id: id(&input)?,
            expected_session_id: if is_current {
                Some(input.required("sessionId")?.to_owned())
            } else {
                None
            },
            target,
            force: input.flag("force")?,
            include_protected: input.flag("includeProtected")?,
            paths: (!paths.is_empty()).then_some(paths),
        };
        let command = Command::CheckpointRestore(Box::new(command));
        Ok(answer("restore", call(&rt, &input, command).await?))
    });
}

fn work(commands: &mut Commands) {
    commands.on("stop", stop);
    commands.on("queue.edit", |rt, input| async move {
        let text = input.get("text").and_then(Value::as_str).map(str::to_owned);
        let text = text.ok_or_else(|| Error::invalid("id and text are required"))?;
        let id = id(&input)?;
        send(&rt, &input, Command::QueueEdit { id, text }).await
    });
    commands.on("queue.hold", |rt, input| async move {
        let held = input.get("held") == Some(&Value::Bool(true));
        let id = id(&input)?;
        send(&rt, &input, Command::QueueHold { id, held }).await
    });
    commands.on("queue.remove", |rt, input| async move {
        let id = id(&input)?;
        send(&rt, &input, Command::QueueRemove { id }).await
    });
    commands.on("queue.send", |rt, input| async move {
        let id = id(&input)?;
        send(&rt, &input, Command::QueueSend { id }).await
    });
    commands.on("tool.cancel", |rt, input| async move {
        let call_id = input.required("callId")?.to_owned();
        send(&rt, &input, Command::ToolCancel { call_id }).await
    });
    commands.on("subagent.message", |rt, input| async move {
        let message = ChatPost::parse(input.get("message").cloned().unwrap_or_default())?;
        send(&rt, &input, Command::SubagentMessage { message }).await
    });
    commands.on("subagent.stop", |rt, input| async move {
        let id = id(&input)?;
        send(&rt, &input, Command::SubagentStop { id }).await
    });
    commands.on("jobs.list", |rt, input| async move {
        let result = call(&rt, &input, Command::JobsList).await?;
        Ok(object_or(result, json!({ "jobs": [] })))
    });
    commands.on("jobs.stop", |rt, input| async move {
        let id = id(&input)?;
        let result = call(&rt, &input, Command::JobsStop { id }).await?;
        Ok(object_or(result, json!({ "job": null })))
    });
    commands.on("plan.set", |rt, input| async move {
        let approved = input.get("approved").and_then(Value::as_str);
        let command = Command::PlanSet {
            active: input.flag("active")?,
            approved: approved.map(str::to_owned),
        };
        Ok(json!({ "plan": call(&rt, &input, command).await? }))
    });
    commands.on("context.compact", |rt, input| async move {
        let focus = input
            .get("focus")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let focus = utf16::head(focus.trim(), FOCUS_MAX).to_owned();
        let action: Option<CompactAction> = field(&input, "action").ok().flatten();
        let command = Command::ContextCompact {
            focus: (!focus.is_empty()).then_some(focus),
            action,
        };
        let result = call(&rt, &input, command).await?;
        Ok(object_or(result, json!({})))
    });
}

pub(super) fn add(commands: &mut Commands) {
    work(commands);
    approvals(commands);
    questions(commands);
    checkpoints(commands);
    commands.on("summary.interaction", |rt, input| async move {
        let named = input.optional_id("sessionId")?;
        let (Some(session), Some(summary)) = (named, input.optional_id("summaryId")?) else {
            return Err(Error::invalid("sessionId and summaryId are required"));
        };
        let interaction = input.get("interaction").cloned().unwrap_or_default();
        let interaction = SummaryInteraction::parse(interaction)?;
        rt.app
            .pool
            .receive_summary_interaction(session, summary, interaction);
        Ok(Value::Null)
    });
    let pages = Arc::new(HistoryPages::default());
    commands.on("events.replay", move |rt, input| {
        let pages = pages.clone();
        async move {
            let session_id = input.optional_id("sessionId")?;
            let session_id = session_id.ok_or_else(|| Error::invalid("sessionId is required"))?;
            let load = async {
                let mut replay = rt.app.pool.replay(session_id);
                if let Some(home) = &rt.app.lines {
                    let line = home.runtime.by_session(Some(session_id))?;
                    let projection = Projection::new(&line);
                    let shown = |entry: StampedEvent| {
                        let event: Event = projection.apply(entry.event)?;
                        Some(StampedEvent { event, ..entry })
                    };
                    replay.events = replay.events.into_iter().filter_map(shown).collect();
                }
                Ok(serde_json::to_value(replay)?)
            };
            let replay = pages.page(&input, session_id, Box::pin(load)).await?;
            Ok(json!({ "replay": replay }))
        }
    });
}
