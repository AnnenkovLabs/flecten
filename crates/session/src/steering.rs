//! The messages a running turn takes in at its next boundary.

use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::event::RunRole;
use fl_events::queue::QueueItem;
use fl_events::queue::QueueItemState;
use fl_ports::{SessionOptions, SteeringMessage};
use futures_util::future::try_join_all;

use crate::media::{AttachmentRequest, session_attachments};
use crate::run_input::{runtime_contexts, with_run_context};
use crate::runtime::Runtime;

/// Takes what waits: notices of the app, ends of background commands, then what was typed. A typed
/// message that cannot be read ends the run and is cancelled.
pub(crate) fn take_session_steering(
    runtime: &Arc<Runtime>,
    session_id: &str,
) -> BoxFuture<'static, Result<Vec<SteeringMessage>>> {
    let (runtime, session_id) = (runtime.clone(), session_id.to_owned());
    Box::pin(async move {
        let items = runtime.step(take_items).await??;
        if !items.is_empty() {
            runtime.save_queue().await?;
        }
        let options = runtime.options();
        let typed = items
            .iter()
            .enumerate()
            .map(|(index, item)| steering_message(item, index == 0, &session_id, &options));
        let typed = match try_join_all(typed).await {
            Ok(typed) => typed,
            Err(error) => {
                let ids = items.into_iter().map(|item| item.id).collect();
                if runtime
                    .step(move |runtime| cancel_sending(runtime, ids))
                    .await?
                {
                    runtime.save_queue().await?;
                }
                return Err(error);
            }
        };
        let mut messages = match &options.take_notices {
            Some(take) => take().await,
            None => Vec::new(),
        };
        messages.extend(runtime.jobs.take(&session_id));
        messages.extend(typed);
        Ok(messages)
    })
}

fn take_items(runtime: &Arc<Runtime>) -> Result<Vec<QueueItem>> {
    let mut state = runtime.state();
    let items = state.steering.take_at_boundary();
    items
        .iter()
        .map(|item| state.queue.take_by_id(&item.id))
        .collect()
}

/// Cancels those of the items that are still on their way. Tells whether there were any.
pub(crate) fn cancel_sending(runtime: &Arc<Runtime>, ids: Vec<String>) -> bool {
    let mut state = runtime.state();
    let mut any = false;
    for id in ids {
        let sending = state
            .queue
            .list()
            .iter()
            .any(|item| item.id == id && item.state == QueueItemState::Sending);
        any |= sending && state.queue.mark_cancelled(&id).is_ok();
    }
    any
}

async fn steering_message(
    item: &QueueItem,
    first: bool,
    session_id: &str,
    options: &SessionOptions,
) -> Result<SteeringMessage> {
    // A slash command means the same here as at the start of a run.
    let expanded = match &options.expand_prompt {
        Some(expand) => expand(item.text.clone()).await?,
        None => item.text.clone(),
    };
    let request = AttachmentRequest {
        paths: item.attachments.clone().unwrap_or_default(),
        snapshot: item.attachment_snapshot.clone(),
        strict: false,
        inline_source: None,
    };
    let loaded = session_attachments(request, session_id, options).await?;
    let own = item.contexts.clone().unwrap_or_default();
    let from_person = first && options.role != Some(RunRole::Worker);
    let contexts = runtime_contexts(&own, session_id, from_person, options);
    let attached = !loaded.blocks.is_empty() || !loaded.media.is_empty();
    Ok(SteeringMessage {
        text: with_run_context(&expanded, &loaded.blocks, &contexts),
        notice: false,
        actor: item.actor,
        orchestrator: item.orchestrator.clone(),
        queue_id: Some(item.id.clone()),
        written_at: i64::try_from(item.created_at).ok(),
        voice_share: item.voice_share.map(f64::from),
        surface: item.surface,
        display: Some(item.text.clone()),
        attachments: loaded.parts,
        attachment_refs: loaded.media,
        attachment_snapshot: attached.then_some(loaded.snapshot),
        contexts: own,
    })
}
