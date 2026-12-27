//! Commands about messages that wait, and answers that become such messages.

use std::sync::Arc;

use fl_base::Result;
use fl_events::command::QueueAdd;
use fl_events::event::RunRole;
use fl_events::queue::{NewQueueItem, QueueItem, QueueItemMode, QueueItemState, RunQueue};
use fl_proto::actor::Actor;
use fl_proto::question::{QuestionAnswer, format_question_answers, format_question_dismissal};
use serde_json::{Value, json};

use crate::commands::{Answer, now};
use crate::media::{AttachmentRequest, session_attachments};
use crate::runtime::Runtime;

/// Who wrote an answer.
#[derive(Default)]
pub(crate) struct By {
    pub actor: Option<Actor>,
    pub orchestrator: Option<String>,
}

/// Leaves a message. The same id twice stays one message.
pub(crate) fn add(runtime: &Arc<Runtime>, command: QueueAdd) -> Answer {
    let known = {
        let state = runtime.state();
        let known = command
            .id
            .as_ref()
            .and_then(|id| find(state.queue.list(), id));
        known.map(|item| json!({ "item": item, "queue": state.queue.list() }))
    };
    if let Some(known) = known {
        return now(Ok(known));
    }
    let session_id = runtime.reserve_session_id();
    let options = runtime.options();
    let paths = command.attachments.clone().unwrap_or_default();
    // What was attached is kept as it is now, and not as it will be when the message goes out.
    let freeze =
        command.attachment_snapshot.is_none() && !paths.is_empty() && options.save_media.is_some();
    if !freeze {
        return saved(runtime, put(runtime, command));
    }
    let runtime = runtime.clone();
    Box::pin(async move {
        let inline = command.inline_images.clone();
        let request = AttachmentRequest {
            paths,
            snapshot: None,
            strict: false,
            inline_source: inline.map(|images| (command.text.clone(), images)),
        };
        let snapshot = session_attachments(request, &session_id, &options)
            .await?
            .snapshot;
        let command = QueueAdd {
            attachment_snapshot: Some(snapshot),
            ..command
        };
        let added = runtime.step(move |runtime| saved(runtime, put(runtime, command)));
        added.await?.await
    })
}

fn find<'a>(items: &'a [QueueItem], id: &str) -> Option<&'a QueueItem> {
    items.iter().find(|item| item.id == id)
}

fn put(runtime: &Runtime, command: QueueAdd) -> Result<QueueItem> {
    let mode = command.mode.unwrap_or(QueueItemMode::Queue);
    enqueue(
        runtime,
        NewQueueItem {
            text: command.text,
            mode: Some(mode),
            attachments: command.attachments,
            id: command.id,
            contexts: command.contexts,
            attachment_snapshot: command.attachment_snapshot,
            actor: command.actor,
            voice_share: command.voice_share,
            surface: command.surface,
            orchestrator: command.orchestrator,
        },
    )
}

/// Adds a message, and gives it to the running turn when it is meant for it. A run that answers a
/// click in a summary takes nothing in, so there it waits.
fn enqueue(runtime: &Runtime, new: NewQueueItem) -> Result<QueueItem> {
    let mut state = runtime.state();
    let wake = state.active.as_ref().is_some_and(|run| run.summary_wake);
    let mode = if wake {
        Some(QueueItemMode::Queue)
    } else {
        new.mode
    };
    let item = state.queue.add(NewQueueItem { mode, ..new })?;
    if item.mode == QueueItemMode::Steer && item.state == QueueItemState::Pending {
        state.steering.push(&item);
    }
    Ok(item)
}

/// Writes the queue, then answers with the message and the queue.
fn saved(runtime: &Arc<Runtime>, item: Result<QueueItem>) -> Answer {
    let item = match item {
        Ok(item) => item,
        Err(error) => return now(Err(error)),
    };
    let write = runtime.save_queue();
    let runtime = runtime.clone();
    Box::pin(async move {
        write.await?;
        Ok(json!({ "item": item, "queue": runtime.state().queue.list() }))
    })
}

/// Changes the text of a message that waits.
pub(crate) fn edit(runtime: &Arc<Runtime>, id: &str, text: &str) -> Answer {
    saved(runtime, change(runtime, |queue| queue.edit(id, text)))
}

/// Holds a waiting message back while the user rewrites it, or lets it go.
pub(crate) fn hold(runtime: &Arc<Runtime>, id: &str, held: bool) -> Answer {
    let mut state = runtime.state();
    if held {
        if let Err(error) = state.queue.hold(id) {
            return now(Err(error));
        }
        state.steering.withdraw(id);
    } else {
        state.queue.release(id);
        if let Some(item) = find(state.queue.list(), id).cloned() {
            state.steering.push(&item);
        }
    }
    now(Ok(json!({ "queue": state.queue.list() })))
}

/// Takes a message back.
pub(crate) fn remove(runtime: &Arc<Runtime>, id: &str) -> Answer {
    let removed = change(runtime, |queue| {
        let removed = queue.remove(id)?;
        Ok(QueueItem {
            state: QueueItemState::Cancelled,
            ..removed
        })
    });
    saved(runtime, removed)
}

/// Sends a message now: into the running turn, or as the next run.
pub(crate) fn send(runtime: &Arc<Runtime>, id: &str) -> Answer {
    saved(runtime, change(runtime, |queue| queue.promote(id, None)))
}

/// Changes one message, in the queue and among those for the running turn.
fn change(
    runtime: &Runtime,
    change: impl FnOnce(&mut RunQueue) -> Result<QueueItem>,
) -> Result<QueueItem> {
    let mut state = runtime.state();
    let item = change(&mut state.queue)?;
    state.steering.push(&item);
    Ok(item)
}

/// Resolves a question. Nobody waits for the answer to a question in the background, so it reaches
/// the model as a message.
pub(crate) fn answer_question(
    runtime: &Arc<Runtime>,
    id: &str,
    answers: Vec<QuestionAnswer>,
    note: Option<&str>,
    by: By,
) -> Answer {
    let pending = runtime.questions.get(id);
    let resolution = runtime.questions.respond(id, answers, note);
    let (Some(resolution), Some(pending)) = (&resolution, pending) else {
        return now(Ok(json!(resolution)));
    };
    let mode = if runtime.busy() {
        Some(QueueItemMode::Steer)
    } else {
        let worker = runtime.options().role == Some(RunRole::Worker);
        (!worker).then_some(QueueItemMode::Queue)
    };
    let Some(mode) = mode.filter(|_| pending.background == Some(true)) else {
        return now(Ok(json!(resolution)));
    };
    let text = format_question_answers(
        &pending.questions,
        &resolution.answers,
        resolution.note.as_deref(),
        "Background question answered:",
    );
    message(runtime, text, mode, by, json!(resolution))
}

/// Closes a question without an answer.
pub(crate) fn dismiss_question(runtime: &Arc<Runtime>, id: &str, note: Option<&str>) -> Answer {
    let pending = runtime.questions.get(id);
    let resolution = runtime.questions.dismiss(id, note);
    let reply = json!(resolution);
    let tells = pending
        .filter(|pending| pending.background == Some(true) && runtime.busy())
        .zip(resolution);
    let Some((pending, resolution)) = tells else {
        return now(Ok(reply));
    };
    let text = format_question_dismissal(&pending.questions, resolution.note.as_deref());
    message(runtime, text, QueueItemMode::Steer, By::default(), reply)
}

/// Leaves a message of the session itself and answers with `reply` once it is written.
fn message(
    runtime: &Arc<Runtime>,
    text: String,
    mode: QueueItemMode,
    by: By,
    reply: Value,
) -> Answer {
    let added = enqueue(
        runtime,
        NewQueueItem {
            text,
            mode: Some(mode),
            actor: by.actor,
            orchestrator: by.orchestrator,
            ..NewQueueItem::default()
        },
    );
    if let Err(error) = added {
        return now(Err(error));
    }
    let write = runtime.save_queue();
    Box::pin(async move {
        write.await?;
        Ok(reply)
    })
}
