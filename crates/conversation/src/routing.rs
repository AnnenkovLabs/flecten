//! Commands that belong to one of the two sessions of a chat, or to both.

use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::Command;
use fl_ports::{CommandReply, SessionHandle, SessionPeek};
use fl_proto::actor::Actor;
use fl_proto::question::format_question_answers;
use serde_json::{Value, json};

/// The answer of a command, already on its way.
pub(crate) type Reply = BoxFuture<'static, Result<CommandReply>>;

/// What an idle Worker has to hear: the answer to a question that did not hold him up.
pub(crate) struct LateAnswer {
    pub prompt: String,
    pub actor: Option<Actor>,
    pub orchestrator: Option<String>,
}

type Session = Arc<dyn SessionHandle>;

/// Compacts only the context of the Worker; the Talker keeps the whole conversation.
pub(crate) fn compact(worker: &Session, command: Command) -> Reply {
    let reply = worker.send(command);
    Box::pin(async move {
        let mut reply = match reply.await?.into_json()? {
            Value::Object(reply) => reply,
            _ => serde_json::Map::new(),
        };
        for name in ["compacted", "scheduled"] {
            let done = reply.get(name).and_then(Value::as_bool).unwrap_or(false);
            reply.insert(name.to_owned(), done.into());
        }
        Ok(CommandReply::Json(Value::Object(reply)))
    })
}

/// `subagent.stop`, `jobs.list` and `jobs.stop`: whoever has the job answers.
pub(crate) fn shared_job(worker: &Session, talker: &Session, command: Command) -> Reply {
    let ours = worker.send(command.clone());
    if let Command::JobsStop { .. } = command {
        let talker = talker.clone();
        return Box::pin(async move {
            let ours = ours.await?.into_json()?;
            if !ours["job"].is_null() {
                return Ok(CommandReply::Json(ours));
            }
            talker.send(command).await
        });
    }
    let theirs = talker.send(command.clone());
    Box::pin(async move {
        let (ours, theirs) = (ours.await?.into_json()?, theirs.await?.into_json()?);
        Ok(CommandReply::Json(match command {
            Command::SubagentStop { .. } => {
                json!({ "stopped": ours["stopped"] == true || theirs["stopped"] == true })
            }
            _ => {
                let jobs = [&ours, &theirs].into_iter();
                let jobs = jobs.filter_map(|reply| reply["jobs"].as_array());
                json!({ "jobs": jobs.flatten().collect::<Vec<_>>() })
            }
        }))
    })
}

/// Sends the same command to both and gives both answers, the Talker's first.
pub(crate) fn to_both(first: Reply, second: Reply) -> Reply {
    Box::pin(async move {
        let answers = [first.await?.into_json()?, second.await?.into_json()?];
        Ok(CommandReply::Json(answers.into_iter().collect()))
    })
}

/// Answers of the user to approvals and questions go to the session that waits for them. The second
/// value is what an idle Worker has to hear once the answer is taken.
pub(crate) fn to_waiter(
    worker: &Session,
    talker: &Session,
    command: Command,
    worker_idle: bool,
) -> (Reply, Option<LateAnswer>) {
    let split = |ids: &[String]| -> (Vec<String>, Vec<String>) {
        ids.iter().cloned().partition(|id| worker.waits_for(id))
    };
    let (id, late) = match &command {
        Command::ApprovalAllowAll { ids } => {
            let (ours, theirs) = split(ids);
            let theirs = talker.send(Command::ApprovalAllowAll { ids: theirs });
            let ours = worker.send(Command::ApprovalAllowAll { ids: ours });
            return (to_both(theirs, ours), None);
        }
        Command::ApprovalDenyAll { ids } => {
            let (ours, theirs) = split(ids);
            let theirs = talker.send(Command::ApprovalDenyAll { ids: theirs });
            let ours = worker.send(Command::ApprovalDenyAll { ids: ours });
            return (to_both(theirs, ours), None);
        }
        Command::QuestionRespond {
            id,
            answers,
            note,
            actor,
            orchestrator,
        } => {
            let state = worker.peek().state.filter(|_| worker_idle);
            let questions = state.and_then(|state| state.questions).unwrap_or_default();
            let question = questions.into_iter().find(|question| question.id == *id);
            let question = question.filter(|question| question.background == Some(true));
            let late = question.map(|question| LateAnswer {
                prompt: format_question_answers(
                    &question.questions,
                    answers,
                    note.as_deref(),
                    "Background question answered:",
                ),
                actor: *actor,
                orchestrator: orchestrator.clone().filter(|_| actor.is_some()),
            });
            (id, late)
        }
        Command::ApprovalRespond { id, .. } | Command::QuestionDismiss { id, .. } => (id, None),
        _ => return (talker.send(command), None),
    };
    if worker.waits_for(id) {
        (worker.send(command), late)
    } else {
        (talker.send(command), None)
    }
}

/// What both sessions do, as one chat.
pub(crate) fn peek(talker: &Session, worker: &Session) -> SessionPeek {
    let (chat, work) = (talker.peek(), worker.peek());
    SessionPeek {
        queue: chat.queue + work.queue,
        jobs: chat.jobs + work.jobs + usize::from(worker.is_busy()),
        approvals: chat.approvals + work.approvals,
        ..chat
    }
}
