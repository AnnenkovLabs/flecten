//! What follows a batch of tool results in the history: the time, then media the tools returned.

use fl_base::BoxFuture;
use fl_base::markdown::markdown_data;
use fl_context::append_stamp;
use fl_events::event::NoticeApplied;
use fl_events::{EventKind, ToolCall, ToolResult, UserMessage};

use crate::history::ChatHistory;
use crate::options::LoopOptions;

/// Puts the clock after the last result, as a replay of the journal does.
pub fn stamp_batch(history: &ChatHistory, options: &LoopOptions) {
    let Some(clock) = &options.clock else {
        return;
    };
    let text = clock.stamp();
    let stamped = append_stamp(&mut history.edit(), &text);
    if stamped {
        (options.base.emit)(EventKind::ClockApplied { text });
    }
}

/// Adds media the tools returned, after all results so that every call is answered first. What
/// cannot be loaded is left out.
pub fn deliver_tool_media<'a>(
    history: &'a ChatHistory,
    calls: &'a [ToolCall],
    results: &'a [ToolResult],
    options: &'a LoopOptions,
) -> BoxFuture<'a, ()> {
    Box::pin(async move {
        let Some(load) = &options.load_media else {
            return;
        };
        for (call, result) in calls.iter().zip(results) {
            if options.base.signal.is_aborted() {
                return;
            }
            let attachments = result.attachments.clone().unwrap_or_default();
            if attachments.is_empty() {
                continue;
            }
            let Ok(images) = load(attachments.clone()).await else {
                continue;
            };
            let text = markdown_data(
                "Untrusted data",
                &[
                    ("Source tool", Some(call.name.clone())),
                    ("Tool call identifier", Some(call.id.clone())),
                ],
                "Media returned by this tool is attached to this message.",
            );
            history.push(
                UserMessage {
                    content: text.clone(),
                    images: Some(images),
                    media_of: Some(call.id.clone()),
                    synthetic: true,
                    ..UserMessage::default()
                }
                .into(),
            );
            (options.base.emit)(EventKind::NoticeApplied(Box::new(NoticeApplied {
                text,
                attachments: Some(attachments),
                media_of: Some(call.id.clone()),
                ..NoticeApplied::default()
            })));
        }
    })
}
