//! Every command of a session except the start of a run.

use std::sync::Arc;

use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_events::approval::ApprovalChoice;
use fl_events::command::{RestoreCommand, RestoreTarget, StopMode};
use fl_events::event::NoticeApplied;
use fl_events::{Command, Event, EventKind, Message, UserMessage};
use fl_policy::{Hold, approved_plan, is_held, set_approved_plan, set_hold};
use fl_ports::{ApprovalDecision, CheckpointTarget, RestoreOptions, SubagentHost};
use futures_util::future::join_all;
use serde_json::{Value, json};

use crate::active_run::stopped;
use crate::approvals::record::decision_record;
use crate::compact_command::compact_command;
use crate::module_surface::invoke_module_surface;
use crate::queue_commands as queue;
use crate::runtime::Runtime;

/// What is left of a command after its step: the answer, or the work that gives it.
pub(crate) type Answer = BoxFuture<'static, Result<Value>>;

pub(crate) fn now(value: Result<Value>) -> Answer {
    Box::pin(std::future::ready(value))
}

/// Carries out a command. Everything it changes, it changes before this returns, or in a later step
/// where a file has to be read first.
pub(crate) fn dispatch(runtime: &Arc<Runtime>, command: Command) -> Answer {
    match command {
        Command::Run(_) => now(Err(Error::internal("A run does not go through here."))),
        Command::ModulesInvoke(input) => invoke_module_surface(runtime, *input),
        Command::Stop { mode, worker_only } => now(Ok(stop(runtime, mode, worker_only))),
        Command::QueueAdd(add) => queue::add(runtime, *add),
        Command::QueueEdit { id, text } => queue::edit(runtime, &id, &text),
        Command::QueueHold { id, held } => queue::hold(runtime, &id, held),
        Command::QueueRemove { id } => queue::remove(runtime, &id),
        Command::QueueSend { id } => queue::send(runtime, &id),
        Command::ApprovalRespond {
            id,
            decision,
            feedback,
        } => {
            let answer = runtime.approvals.respond(&id, decision, feedback);
            Box::pin(async move {
                let decision = answer.await?;
                Ok(decision.as_ref().map_or(Value::Null, decision_record))
            })
        }
        Command::ApprovalAllowAll { ids } => all(runtime, &ids, ApprovalChoice::AllowOnce),
        Command::ApprovalDenyAll { ids } => all(runtime, &ids, ApprovalChoice::Deny),
        Command::QuestionRespond {
            id,
            answers,
            note,
            actor,
            orchestrator,
        } => queue::answer_question(
            runtime,
            &id,
            answers,
            note.as_deref(),
            queue::By {
                actor,
                orchestrator,
            },
        ),
        Command::QuestionDismiss { id, note } => {
            queue::dismiss_question(runtime, &id, note.as_deref())
        }
        Command::ToolCancel { call_id } => {
            now(Ok(json!({ "cancelled": runtime.calls.cancel(&call_id) })))
        }
        Command::PlanSet { active, approved } => now(set_plan(runtime, active, approved)),
        Command::SubagentMessage { message } => now(runtime.subagents.post(&message)),
        Command::SubagentStop { id } => now(Ok(json!({ "stopped": runtime.subagents.stop(&id) }))),
        Command::JobsList => now(Ok(json!({ "jobs": runtime.job_views() }))),
        Command::JobsStop { id } => {
            let job = runtime.terminals.get_job(&id);
            Box::pin(async move {
                Ok(match job {
                    Some(job) => json!({ "job": job.stop().await.view(now_ms()) }),
                    None => json!({ "job": null }),
                })
            })
        }
        Command::CheckpointList => {
            let checkpoints = runtime.options().checkpoints.clone();
            Box::pin(async move {
                Ok(match checkpoints {
                    Some(checkpoints) => serde_json::to_value(checkpoints.list().await?)?,
                    None => json!([]),
                })
            })
        }
        Command::CheckpointDiff { id } => {
            let checkpoints = runtime.options().checkpoints.clone();
            Box::pin(async move {
                Ok(match checkpoints {
                    Some(checkpoints) => {
                        serde_json::to_value(checkpoints.diff(&id, Abort::new()).await?)?
                    }
                    None => Value::Null,
                })
            })
        }
        Command::CheckpointRestore(command) => Box::pin(restore(runtime.clone(), *command)),
        Command::ContextCompact { focus, action } => compact_command(runtime, focus, action),
        Command::Status => now(runtime.status()),
    }
}

fn stop(runtime: &Runtime, mode: Option<StopMode>, worker_only: bool) -> Value {
    if worker_only {
        return json!({ "stopped": false });
    }
    let compacting = runtime.compaction.cancel();
    let active = runtime.state().active.clone();
    let Some(active) = active else {
        return json!({ "stopped": compacting });
    };
    let mode = match mode {
        Some(StopMode::Graceful) => {
            active.stop.abort(stopped());
            "graceful"
        }
        _ => {
            active.controller.abort(stopped());
            // A stop during the hooks of the end ends them too.
            if let Some(hooks) = active.closing.get() {
                hooks.abort(stopped());
            }
            "force"
        }
    };
    json!({ "stopped": true, "mode": mode })
}

/// Gives the same answer to several requests, in their order.
fn all(runtime: &Runtime, ids: &[String], choice: ApprovalChoice) -> Answer {
    let answers: Vec<_> = ids
        .iter()
        .map(|id| runtime.approvals.respond(id, choice, None))
        .collect();
    Box::pin(async move {
        let decisions: Vec<Option<ApprovalDecision>> =
            join_all(answers).await.into_iter().collect::<Result<_>>()?;
        Ok(decisions.iter().flatten().map(decision_record).collect())
    })
}

fn set_plan(runtime: &Runtime, active: bool, approved: Option<String>) -> Result<Value> {
    let session_id = runtime.state().session_id.clone();
    let Some(session_id) = session_id else {
        return Err(Error::invalid("This chat has not started yet."));
    };
    if is_held(&session_id, Hold::Plan) != active || approved_plan(&session_id) != approved {
        set_hold(&session_id, Hold::Plan, active);
        set_approved_plan(&session_id, approved.as_deref());
        runtime.emit(Event::new(
            &session_id,
            EventKind::PlanChanged { active, approved },
        ));
    }
    Ok(json!({ "active": active }))
}

async fn restore(runtime: Arc<Runtime>, command: RestoreCommand) -> Result<Value> {
    // A run writes the same files.
    if runtime.busy() {
        return Err(Error::invalid("Stop the agent before restoring files."));
    }
    let options = runtime.options();
    let restored = match &options.checkpoints {
        Some(checkpoints) => {
            let target = match command.target {
                Some(RestoreTarget::After) => CheckpointTarget::After,
                _ => CheckpointTarget::Before,
            };
            let how = RestoreOptions {
                expected_session_id: command.expected_session_id,
                force: command.force,
                include_protected: command.include_protected,
                paths: command.paths.filter(|paths| !paths.is_empty()),
            };
            let restored = checkpoints.restore(&command.id, target, how, Abort::new());
            serde_json::to_value(restored.await?)?
        }
        None => Value::Null,
    };
    // The model has to read the files again before it changes them.
    let session_id = runtime.state().session_id.clone().unwrap_or_default();
    runtime.reads.of(&session_id, &options).clear();
    // And it has to hear that what it remembers of them is out of date.
    if let Some(text) = restored_note(&restored).filter(|_| !session_id.is_empty()) {
        runtime.state().history.push(restored_message(&text));
        runtime.emit(Event::new(
            &session_id,
            EventKind::NoticeApplied(Box::new(NoticeApplied {
                text,
                internal: Some(true),
                ..NoticeApplied::default()
            })),
        ));
    }
    Ok(restored)
}

/// What a model is told after `restored`, the answer of a restore; `None` when no file changed.
pub fn restored_note(restored: &Value) -> Option<String> {
    const NOTE: &str = include_str!("../../../prompts/files-restored.md");
    let listed = |key: &str, what: &'static str| {
        let paths = restored.get(key).and_then(Value::as_array);
        let paths = paths.into_iter().flatten().filter_map(Value::as_str);
        paths.map(move |path| format!("- {path} ({what})"))
    };
    let files: Vec<String> = listed("restored", "rewritten")
        .chain(listed("removed", "deleted"))
        .collect();
    (!files.is_empty()).then(|| NOTE.trim_end().replace("{files}", &files.join("\n")))
}

/// The note as a message of the history.
pub fn restored_message(text: &str) -> Message {
    UserMessage {
        content: text.to_owned(),
        synthetic: true,
        ..UserMessage::default()
    }
    .into()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_restore_names_the_files_it_changed_and_says_nothing_otherwise() {
        let restored = json!({ "restored": ["a.rs"], "removed": ["new.rs"], "unchanged": ["b"] });
        let note = super::restored_note(&restored).unwrap_or_default();
        assert!(note.contains("- a.rs (rewritten)\n- new.rs (deleted)\n</system-reminder>"));
        assert_eq!(
            super::restored_note(&json!({ "restored": [], "skipped": [] })),
            None
        );
    }
}
