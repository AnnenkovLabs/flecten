//! Messages that arrive while the run is busy.

use fl_agent_context::LoopOptions;
use fl_base::Result;
use fl_events::event::{NoticeApplied, SteerApplied};
use fl_events::hooks::{HookInput, HookName, NotificationHookPayload, NotificationLevel};
use fl_events::message::WorkingLanguage;
use fl_events::message_time::{TimeOptions, message_time, with_time};
use fl_events::{EventKind, SentEffort, UserMessage};
use fl_ports::SteeringMessage;
use fl_proto::actor::{Actor, is_human};

use crate::notices::deliver_mail;

/// Adds the messages that wait to the history. Whether there were any.
pub(crate) async fn take_steering(options: &mut LoopOptions) -> Result<bool> {
    let context = &options.base.tool_context;
    let mailbox = match &context.child_inbox {
        Some(mailbox) => {
            // First, because it can be stopped here and the messages below are taken only once.
            mailbox.checkpoint(options.base.signal.clone()).await?;
            Some(mailbox.clone())
        }
        None => context.subagents.as_ref().map(|host| host.inbox()),
    };
    let steered = match &options.take_steering {
        Some(take) => take().await?,
        None => Vec::new(),
    };
    let has_mail = mailbox.is_some_and(|mailbox| deliver_mail(&*mailbox, options));
    let has_any = has_mail || !steered.is_empty();
    for message in steered {
        apply(message, options).await?;
    }
    Ok(has_any)
}

async fn apply(steer: SteeringMessage, options: &mut LoopOptions) -> Result<()> {
    let voice_share = steer.voice_share.map(|share| share as u8);
    let time = (!steer.notice).then(|| {
        let time = TimeOptions {
            written_at: steer.written_at,
            voice_share,
            surface: steer.surface,
            limit: None,
        };
        message_time(&options.history.messages(), fl_base::time::now_ms(), &time)
    });
    let effort = SentEffort::from(options.base.reasoning);
    let language = options.base.language.clone();
    let input = match &language {
        Some(language) => language.input(&steer.text).await?,
        None => steer.text.clone(),
    };
    let shown = steer.display.unwrap_or_else(|| steer.text.clone());
    let is_remembered = !steer.notice && options.allow_user_memory && is_human(steer.actor);
    options.history.push(
        UserMessage {
            content: with_time(&input, time.as_ref().map(|time| time.note.as_str())),
            sent_at: time.as_ref().map(|time| time.sent_at),
            effort: time.is_some().then_some(effort),
            memory_source: is_remembered.then(|| shown.clone()),
            working_language: language.as_ref().map(|_| WorkingLanguage::English),
            source_language: language.map(|language| language.language()),
            recordings: steer
                .attachment_snapshot
                .as_ref()
                .and_then(|s| s.recordings.clone()),
            images: Some(steer.attachments).filter(|images| !images.is_empty()),
            ..UserMessage::default()
        }
        .into(),
    );
    if steer.notice {
        announce(steer.text, options).await;
        (options.base.emit)(EventKind::NoticeApplied(Box::new(NoticeApplied {
            text: input,
            ..NoticeApplied::default()
        })));
        return Ok(());
    }
    // Another agent redirects the run too, but its words are not those of the person.
    if is_human(steer.actor)
        && let Some(dictionary) = &options.dictionary
    {
        dictionary.lock().await.observe(&shown);
    }
    // The reviewer of permissions must not follow a request that a newer message changed.
    if steer.actor != Some(Actor::Twin) {
        options.user_source = None;
    }
    (options.base.emit)(EventKind::SteerApplied(Box::new(SteerApplied {
        input: (input != shown).then_some(input),
        text: shown,
        time,
        effort: Some(effort),
        voice_share,
        surface: steer.surface,
        queue_id: steer.queue_id.filter(|id| !id.is_empty()),
        actor: steer.actor,
        orchestrator: steer.orchestrator.filter(|id| !id.is_empty()),
        attachments: Some(steer.attachment_refs).filter(|files| !files.is_empty()),
        attachment_snapshot: steer.attachment_snapshot,
        contexts: Some(steer.contexts).filter(|contexts| !contexts.is_empty()),
        ..SteerApplied::default()
    })));
    Ok(())
}

/// Tells the hooks of a finished job.
async fn announce(text: String, options: &LoopOptions) {
    let Some(hooks) = &options.base.hooks else {
        return;
    };
    let context = &options.base.tool_context;
    let input = HookInput {
        session_id: context.session_id.to_string(),
        cwd: context.cwd.to_string_lossy().into_owned(),
        notification: Some(NotificationHookPayload {
            level: NotificationLevel::Info,
            message: text,
            code: Some("job_completed".to_owned()),
        }),
        ..HookInput::default()
    };
    let signal = options.base.signal.clone();
    let outcome = hooks.run(HookName::Notification, input, signal).await;
    for run in outcome.runs {
        (options.base.emit)(EventKind::HookFinished {
            hook: Box::new(run),
        });
    }
}

/// Closes the mailbox of a subagent that is about to finish. False when something arrived during
/// its last answer: that gets a turn before the report is sealed.
pub(crate) async fn close_mailbox(options: &LoopOptions) -> Result<bool> {
    let Some(mailbox) = &options.base.tool_context.child_inbox else {
        return Ok(true);
    };
    mailbox.checkpoint(options.base.signal.clone()).await?;
    Ok(mailbox.close_if_empty())
}
