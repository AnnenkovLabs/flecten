use std::sync::Arc;

use fl_agent_context::{LoopOptions, run_in_context_compaction, run_in_context_rewind};
use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_events::message::SentEffort;
use fl_events::{EventKind, Message, ToolCall, ToolResult, UserMessage};
use fl_memory::PageRuntime;
use fl_ports::testing::text_turn;
use fl_proto::compaction::{CompactionReason, CompactionStatus, CompactionTrigger};
use serde_json::{Value, json};

use crate::support::{Marking, answer, bench, compacted, long_page, output, page, with_writer};

/// The last call of the history asked for a summary of its page.
fn asked(data: Value) -> (Vec<Message>, [ToolCall; 1], [ToolResult; 1]) {
    let mut messages = long_page(3, 2_000);
    let ask = answer(
        "Page done.",
        &[("ask", "context", json!({"op": "summarize"}))],
    );
    let calls = ask.as_assistant().unwrap().tool_calls.clone();
    messages.extend([ask, output("ask", "context", "Summarizing.")]);
    let result = ToolResult {
        data: Some(data),
        ..ToolResult::ok("Summarizing.".to_owned())
    };
    (messages, [calls[0].clone()], [result])
}

#[tokio::test]
async fn the_model_ends_a_page_itself() {
    let folder = temp_dir();
    let (messages, calls, results) =
        asked(json!({"kind": "context_page_summarize", "focus": "фокус"}));
    let mut chat = bench(&folder, 100_000, messages);
    chat.options.language = Some(Arc::new(Marking { broken: false }));
    with_writer(&mut chat);
    chat.provider.push(text_turn(&page("Read the parser.")));
    let options = LoopOptions::new(chat.options.clone(), chat.history.clone());
    let pages = PageRuntime::new(chat.history.reader(), None, Vec::new());
    let done = run_in_context_compaction(&chat.history, &calls, &results, &options, &pages).await;
    assert!(done.unwrap());

    let requests = chat.provider.requests();
    assert_eq!(requests.len(), 1);
    let sent = &requests[0].messages;
    // The call that asked is gone, and the focus was translated once.
    assert_eq!(sent.len(), 1 + 6 + 1);
    assert!(sent.last().unwrap().content().ends_with("on: en(фокус)"));
    assert_eq!(chat.history.len(), 1);
    let event = compacted(&chat);
    assert_eq!(event.trigger, Some(CompactionTrigger::Agent));
    assert_eq!(
        (event.kept, event.focus.as_deref()),
        (Some(0), Some("фокус"))
    );
    let rows: Vec<_> = chat
        .events()
        .into_iter()
        .filter_map(|event| match event {
            EventKind::ContextCompaction(progress) => Some((progress.status, progress.id)),
            _ => None,
        })
        .collect();
    assert_eq!(rows, [(CompactionStatus::Started, event.id.unwrap())]);

    let other = [ToolResult::ok("text".to_owned())];
    let none = run_in_context_compaction(&chat.history, &calls, &other, &options, &pages).await;
    assert!(!none.unwrap());
}

#[tokio::test]
async fn a_page_ends_without_the_model_too() {
    let folder = temp_dir();
    let (messages, calls, results) = asked(json!({"kind": "context_page_summarize"}));
    let mut chat = bench(&folder, 100_000, messages);
    with_writer(&mut chat);
    chat.provider.push(text_turn("no"));
    let options = LoopOptions::new(chat.options.clone(), chat.history.clone());
    let pages = PageRuntime::new(chat.history.reader(), None, Vec::new());
    let done = run_in_context_compaction(&chat.history, &calls, &results, &options, &pages).await;
    assert!(done.unwrap());
    assert_eq!(chat.provider.requests().len(), 1);
    assert_eq!(compacted(&chat).fallback, Some(true));
}

#[tokio::test]
async fn a_stopped_page_summary_changes_nothing() {
    let folder = temp_dir();
    let (messages, calls, results) = asked(json!({"kind": "context_page_summarize"}));
    let mut chat = bench(&folder, 100_000, messages.clone());
    with_writer(&mut chat);
    let stop = Abort::new();
    stop.cancel();
    chat.options.stop_signal = Some(stop);
    let options = LoopOptions::new(chat.options.clone(), chat.history.clone());
    let pages = PageRuntime::new(chat.history.reader(), None, Vec::new());
    let done = run_in_context_compaction(&chat.history, &calls, &results, &options, &pages).await;
    assert!(done.unwrap_err().is_cancelled());
    assert_eq!(*chat.history.messages(), messages);
    assert_eq!(chat.ends(), [CompactionReason::Aborted]);
}

#[test]
fn a_rewind_starts_the_page_over() {
    let folder = temp_dir();
    let (mut messages, _, results) = asked(json!({
        "kind": "context_page_rewind", "summary": "The cache is no help.", "next": "Try the index."
    }));
    if let Message::User(turn) = &mut messages[0] {
        **turn = UserMessage {
            effort: Some(SentEffort::High),
            ..(**turn).clone()
        };
    }
    let chat = bench(&folder, 100_000, messages);
    let options = LoopOptions::new(chat.options.clone(), chat.history.clone());
    let pages = PageRuntime::new(chat.history.reader(), None, Vec::new());
    assert!(run_in_context_rewind(
        &chat.history,
        &results,
        &options,
        &pages
    ));
    let messages = chat.history.messages();
    assert!(messages.len() <= 2);
    assert_eq!(fl_context::last_effort(&messages), Some(SentEffort::High));
    let last = messages.last().unwrap().content();
    assert!(last.contains("The cache is no help.") && last.contains("Try the index."));
    let events = chat.events();
    assert!(matches!(
        &events[0],
        EventKind::ContextRewound { focus: None, .. }
    ));
    assert!(matches!(&events[1], EventKind::ContextUsage { .. }));
}
