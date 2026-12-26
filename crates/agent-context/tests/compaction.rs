use std::sync::{Arc, Mutex};

use fl_agent_context::{
    CompactionCause, CompactionRequest, compact_context_if_needed, compactable,
};
use fl_base::testing::temp_dir;
use fl_base::{Abort, BoxFuture, codes};
use fl_context::CompactionState;
use fl_events::event::CompactionSource;
use fl_events::hooks::{CompactHookReason, HookInput, HookName, HookOutcome};
use fl_events::message::SentEffort;
use fl_events::{EventKind, Message};
use fl_ports::HookRunner;
use fl_proto::compaction::{CompactionReason, CompactionStatus, CompactionTrigger};

use crate::support::{Marking, answer, bench, compacted, long_page, pages, person, prose};

/// Blocks a compaction when asked and keeps what it was told.
#[derive(Default)]
struct Hooks {
    block: Option<String>,
    seen: Mutex<Vec<(HookName, HookInput)>>,
}

impl HookRunner for Hooks {
    fn has(&self, _: HookName) -> bool {
        true
    }
    fn run(&self, event: HookName, input: HookInput, _: Abort) -> BoxFuture<'static, HookOutcome> {
        self.seen.lock().unwrap().push((event, input));
        let outcome = HookOutcome {
            blocked: self.block.is_some(),
            reason: self.block.clone(),
            ..HookOutcome::default()
        };
        Box::pin(async { outcome })
    }
}

#[tokio::test]
async fn a_request_puts_a_summary_in_the_place_of_finished_pages() {
    let folder = temp_dir();
    let mut messages = pages();
    if let Message::User(turn) = &mut messages[0] {
        turn.effort = Some(SentEffort::High);
    }
    let mut chat = bench(&folder, 100_000, messages);
    let hooks = Arc::new(Hooks::default());
    chat.options.hooks = Some(hooks.clone());
    chat.request(CompactionRequest::default());
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(result.compacted);

    let messages = chat.history.messages();
    assert_eq!(messages.len(), 3);
    let summary = messages[0].as_user().unwrap();
    assert!(!summary.synthetic);
    assert!(summary.content.contains("Fix the parser."));
    assert_eq!(summary.sent_at, Some(1_700_000_000_000));
    assert_eq!(summary.context_summary.as_ref().unwrap().page, 1);
    assert_eq!(messages[1].content(), "Now the lexer.");

    let event = compacted(&chat);
    assert_eq!(event.trigger, Some(CompactionTrigger::Manual));
    assert_eq!(event.source, Some(CompactionSource::Deterministic));
    assert_eq!((event.kept, event.after), (Some(2), Some(result.used)));
    assert_eq!((event.display_summary, event.fallback), (None, None));
    assert!(event.before > event.after);
    assert_eq!(event.summary, summary.content);
    assert_eq!(
        (event.effort, summary.effort),
        (Some(SentEffort::High), Some(SentEffort::High))
    );
    let started = chat.events().into_iter().find_map(|event| match event {
        EventKind::ContextCompaction(progress) => Some(progress),
        _ => None,
    });
    let started = started.unwrap();
    assert_eq!(started.status, CompactionStatus::Started);
    assert_eq!(Some(started.id), event.id);
    assert!(chat.ends().is_empty());

    let seen = hooks.seen.lock().unwrap();
    let told: Vec<_> = seen
        .iter()
        .map(|(name, input)| {
            let compact = input.compact.as_ref().unwrap();
            (*name, compact.reason, compact.tokens_after)
        })
        .collect();
    let manual = CompactHookReason::Manual;
    assert_eq!(
        told,
        [
            (HookName::Compact, manual, None),
            (HookName::PostCompact, manual, Some(result.used))
        ]
    );
}

#[tokio::test]
async fn nothing_changes_when_there_is_nothing_to_gain() {
    let folder = temp_dir();
    let mut chat = bench(&folder, 100_000, vec![person("Hi."), answer("Hello.", &[])]);
    let id = Some("c_waiting".to_owned());
    chat.request(CompactionRequest {
        id,
        ..CompactionRequest::default()
    });
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(!result.compacted);
    assert_eq!(result.reason, Some(CompactionReason::NothingToCompact));
    // The row that waited on screen ends.
    assert_eq!(chat.ends(), [CompactionReason::NothingToCompact]);
    assert_eq!(chat.history.len(), 2);

    // Without a row nothing is said, and a routine check stays silent too.
    let quiet = bench(&folder, 100_000, pages());
    compact_context_if_needed(&quiet.history, &quiet.options)
        .await
        .unwrap();
    assert!(quiet.ends().is_empty());
}

#[test]
fn a_summary_alone_is_not_compacted_again() {
    let mut summary = person(&prose(3_000));
    if let Message::User(turn) = &mut summary {
        turn.context_summary = Some(Box::default());
    }
    let rest = [answer("Going on.", &[]), person("And now?")];
    let messages: Vec<Message> = [summary].into_iter().chain(rest).collect();
    assert!(!compactable(&messages, 1_000));
    assert!(compactable(&pages(), 1_000));
}

#[tokio::test]
async fn a_hook_can_refuse_and_a_full_window_then_fails() {
    let folder = temp_dir();
    let hooks = || {
        Some(Arc::new(Hooks {
            block: Some("Not now.".to_owned()),
            ..Hooks::default()
        }) as Arc<dyn HookRunner>)
    };
    let mut chat = bench(&folder, 100_000, pages());
    chat.options.hooks = hooks();
    chat.request(CompactionRequest::default());
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert_eq!(result.reason, Some(CompactionReason::HookDenied));
    assert_eq!(chat.history.len(), pages().len());

    let mut full = bench(&folder, 9_000, pages());
    full.options.limits.working_set_tokens = Some(4_000);
    full.options.hooks = hooks();
    let error = compact_context_if_needed(&full.history, &full.options)
        .await
        .unwrap_err();
    assert_eq!(
        (error.code, &*error.message),
        (codes::CONTEXT_OVERFLOW, "Not now.")
    );
    assert_eq!(full.ends(), [CompactionReason::Error]);
}

#[tokio::test]
async fn a_long_page_is_cut_inside_and_work_goes_on() {
    let folder = temp_dir();
    let chat = bench(&folder, 30_000, long_page(105, 500));
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(result.compacted && result.used < 28_000, "{result:?}");
    let messages = chat.history.messages();
    assert!(messages[0].content().contains("Fix the parser."));
    assert!(messages[1].as_assistant().is_some());
    assert!(
        messages
            .last()
            .unwrap()
            .content()
            .starts_with("line 000000 abc")
    );

    // A second one builds on the first and keeps the request.
    for message in long_page(100, 500).split_off(1) {
        chat.history.push(message);
    }
    compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    let first = chat.history.messages()[0].as_user().unwrap().clone();
    assert!(first.content.contains("Fix the parser."));
    assert_eq!(first.context_summary.unwrap().page, 2);
}

#[tokio::test]
async fn an_overflow_summarizes_the_older_half() {
    let folder = temp_dir();
    let mut chat = bench(&folder, 200_000, long_page(10, 1_000));
    chat.request(CompactionRequest {
        cause: Some(CompactionCause::OverflowHalf),
        ..CompactionRequest::default()
    });
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(result.compacted);
    let event = compacted(&chat);
    assert_eq!(event.trigger, Some(CompactionTrigger::Automatic));
    assert!((8..=12).contains(&event.kept.unwrap()), "{:?}", event.kept);
    assert!(chat.history.messages()[1].as_assistant().is_some());
}

#[tokio::test]
async fn failures_in_a_row_stop_only_the_automatic_compaction() {
    let folder = temp_dir();
    let mut chat = bench(&folder, 9_000, pages());
    chat.options.limits.working_set_tokens = Some(4_000);
    *chat.options.breaker.lock().unwrap() = CompactionState {
        failures: 3,
        open: true,
    };
    let error = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap_err();
    let start = "Context is full and compaction failed (circuit_open):";
    assert!(error.message.starts_with(start), "{}", error.message);
    chat.request(CompactionRequest::default());
    let result = compact_context_if_needed(&chat.history, &chat.options).await;
    assert!(result.unwrap().compacted);
}

#[tokio::test]
async fn a_translated_chat_shows_the_summary_in_its_language() {
    let folder = temp_dir();
    for broken in [false, true] {
        let mut chat = bench(&folder, 100_000, pages());
        chat.options.language = Some(Arc::new(Marking { broken }));
        chat.request(CompactionRequest {
            focus: Some("фокус".to_owned()),
            ..CompactionRequest::default()
        });
        compact_context_if_needed(&chat.history, &chat.options)
            .await
            .unwrap();
        let event = compacted(&chat);
        assert_eq!(event.focus.as_deref(), Some("фокус"));
        // A translation that fails leaves the English text; the history is shorter already.
        let shown = (!broken).then(|| format!("ru({})", event.summary.len()));
        assert_eq!(event.display_summary, shown);
        let messages = chat.history.messages();
        let summary = messages[0].as_user().unwrap();
        assert_eq!(summary.source_language.as_deref(), Some("ru"));
        assert_eq!(summary.working_language.unwrap().as_str(), "en");
    }
}

#[tokio::test]
async fn a_stopped_compaction_leaves_the_history() {
    let folder = temp_dir();
    let mut chat = bench(&folder, 100_000, pages());
    chat.request(CompactionRequest {
        id: Some("c_1".to_owned()),
        ..CompactionRequest::default()
    });
    let stop = Abort::new();
    stop.cancel();
    chat.options.stop_signal = Some(stop);
    let result = compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert_eq!(result.reason, Some(CompactionReason::Aborted));
    assert_eq!(chat.history.len(), pages().len());
    assert_eq!(chat.ends(), [CompactionReason::Aborted]);
}
