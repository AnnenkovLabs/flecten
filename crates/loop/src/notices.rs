//! What the harness tells the model between two requests.

use fl_agent_context::LoopOptions;
use fl_base::Result;
use fl_context::delivery::{Delivered, NextTurn, module_delivery, skill_delivery};
use fl_events::event::NoticeApplied;
use fl_events::{EventKind, UserMessage};
use fl_ports::{Mailbox, format_diagnostic_delta};

/// Files that changed by another hand, told at once.
const MAX_CHANGED_FILES: usize = 20;

/// Adds a notice of the harness to the history and records it, so that a reopened chat has it too.
pub(crate) fn notify(options: &LoopOptions, text: &str) {
    options.history.push(
        UserMessage {
            content: text.to_owned(),
            synthetic: true,
            ..UserMessage::default()
        }
        .into(),
    );
    (options.base.emit)(EventKind::NoticeApplied(Box::new(NoticeApplied {
        text: text.to_owned(),
        internal: Some(true),
        ..NoticeApplied::default()
    })));
}

/// Hands on what waits in a mailbox. Whether something did.
pub(crate) fn deliver_mail(mailbox: &dyn Mailbox, options: &LoopOptions) -> bool {
    let news = mailbox.notices();
    if !news.is_empty() {
        notify(options, &news);
    }
    !news.is_empty()
}

fn next_turn(options: &LoopOptions) -> NextTurn<'_> {
    let base = &options.base;
    NextTurn {
        session_id: &base.tool_context.session_id,
        system: &base.system,
        tools: &*base.tools,
        context_window: base.limits.window,
        working_set_tokens: base.limits.working_set_tokens,
        reserve_tokens: base.limits.reserve,
        signal: &base.signal,
        emit: &base.emit,
    }
}

fn append(delivered: Option<Delivered>, options: &LoopOptions) {
    if let Some(delivered) = delivered {
        options.history.push(delivered.message);
        (options.base.emit)(delivered.notice);
    }
}

/// Adds the text of the active modules.
pub(crate) async fn deliver_modules(options: &LoopOptions) -> Result<()> {
    if let Some(modules) = &options.modules {
        let messages = options.history.messages();
        append(
            module_delivery(&**modules, &messages, next_turn(options)).await?,
            options,
        );
    }
    Ok(())
}

/// Adds the skills that became ready, and what happened to the files since the last turn.
pub(crate) async fn deliver_news(options: &LoopOptions, is_first_turn: bool) -> Result<()> {
    if let Some(skills) = &options.skills {
        let messages = options.history.messages();
        append(
            skill_delivery(&**skills, &messages, next_turn(options)).await?,
            options,
        );
    }
    if is_first_turn {
        return Ok(());
    }
    let context = &options.base.tool_context;
    // Only a session that can edit files has to know that they changed under it.
    let tools = &options.base.tools;
    if ["edit", "write", "apply_patch"]
        .iter()
        .any(|name| tools.get(name).is_some())
    {
        let changes = context
            .reads
            .detect_external_changes(MAX_CHANGED_FILES)
            .await;
        if !changes.is_empty() {
            let list: Vec<String> = changes
                .iter()
                .map(|change| format!("- {} ({})", change.path, change.status.as_str()))
                .collect();
            notify(
                options,
                &format!(
                    "<system-reminder>\nThe following tracked files changed on disk outside your tool edits. An edit still applies where its old text is unchanged; read a file again before you rely on the rest of it:\n{}\n</system-reminder>",
                    list.join("\n")
                ),
            );
        }
    }
    let late = context.diagnostics.as_ref();
    let late = late.map(|diagnostics| diagnostics.drain_pending());
    let late = format_diagnostic_delta(&context.cwd, &late.unwrap_or_default());
    if !late.is_empty() {
        notify(
            options,
            &format!(
                "<system-reminder>\nBackground language-server diagnostics after recent edits:\n{late}\n</system-reminder>"
            ),
        );
    }
    Ok(())
}
