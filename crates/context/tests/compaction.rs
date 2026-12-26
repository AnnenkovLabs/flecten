use std::sync::Mutex;

use fl_base::{Abort, BoxFuture, Error, Result};
use fl_context::*;
use fl_events::{AssistantMessage, Message, ToolMessage, UserMessage};

struct Fixed {
    answer: Option<&'static str>,
    seen: Mutex<Vec<Message>>,
}

impl Fixed {
    fn new(answer: Option<&'static str>) -> Self {
        Self {
            answer,
            seen: Mutex::default(),
        }
    }
}

impl Summarize for Fixed {
    fn summarize<'a>(
        &'a self,
        old: &'a [Message],
        _: SummarizeContext<'a>,
    ) -> BoxFuture<'a, Result<String>> {
        *self.seen.lock().unwrap() = old.to_vec();
        let answer = self.answer;
        Box::pin(async move {
            answer
                .map(str::to_owned)
                .ok_or_else(|| Error::internal("no"))
        })
    }
}

fn tool(id: &str, content: String, is_error: bool) -> Message {
    ToolMessage {
        tool_call_id: id.to_owned(),
        name: "bash".to_owned(),
        content,
        is_error: is_error.then_some(true),
        ..ToolMessage::default()
    }
    .into()
}

#[tokio::test]
async fn prunes_old_results_and_keeps_recent_ones() {
    let mut messages: Vec<Message> = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|id| tool(id, "B".repeat(4000), false))
        .collect();
    messages.insert(2, tool("error", "E".repeat(4000), true));
    let current = Message::user("current page question".into());
    messages.push(current.clone());
    let summarizer = Fixed::new(Some("  short summary  "));
    let mut input = CompactInput::new("system prompt", &messages, 100_000, 1_000, &summarizer);
    input.keep_recent_tool_results = 2;
    input.old_tool_output_tokens = 100;
    let done = compact_messages(input, &mut CompactionState::default())
        .await
        .unwrap();
    assert!(done.compacted);
    // The error stays: it is below the higher floor of errors.
    assert_eq!(done.pruned, 3);
    assert_eq!(done.messages, vec![current]);
    assert_eq!(done.summary.as_deref(), Some("short summary"));
    let seen = summarizer.seen.lock().unwrap();
    assert!(seen[0].content().starts_with("## Earlier tool result"));
    assert_eq!(seen[2].content().len(), 4000);
    assert_eq!(seen[4].content().len(), 4000);
}

#[tokio::test]
async fn breaker_opens_after_three_failures_but_not_after_aborts() {
    let messages = [Message::user("x".repeat(400)), Message::user("now".into())];
    let failing = Fixed::new(None);
    let mut state = CompactionState::default();

    let mut input = CompactInput::new("s", &messages, 1_000, 100, &failing);
    input.signal = Abort::new();
    input.signal.cancel();
    let stopped = compact_messages(input, &mut state).await.unwrap_err();
    assert_eq!(stopped.code, CompactFailureCode::Aborted);
    assert_eq!(state.failures, 0);

    for attempt in 1..=3 {
        let input = CompactInput::new("s", &messages, 1_000, 100, &failing);
        let failure = compact_messages(input, &mut state).await.unwrap_err();
        assert_eq!(failure.code, CompactFailureCode::SummarizeFailed);
        assert_eq!(failure.attempts, attempt);
    }
    let input = CompactInput::new("s", &messages, 1_000, 100, &failing);
    let failure = compact_messages(input, &mut state).await.unwrap_err();
    assert_eq!(failure.code, CompactFailureCode::CircuitOpen);
    let input = CompactInput::new("s", &messages, 100, 100, &failing);
    let failure = compact_messages(input, &mut state).await.unwrap_err();
    assert_eq!(failure.code, CompactFailureCode::InvalidBudget);
}

#[tokio::test]
async fn trims_an_oversized_current_result_and_leaves_the_page() {
    let messages = [
        Message::user("old ".repeat(2000)),
        Message::user("new".into()),
        tool("big", "line\n".repeat(4000), false),
    ];
    let summarizer = Fixed::new(Some("summary"));
    let input = CompactInput::new("system", &messages, 2_000, 200, &summarizer);
    assert_eq!(page_start_index(&messages), 1);
    let note = UserMessage {
        content: "# Project memory".into(),
        synthetic: true,
        ..UserMessage::default()
    };
    let with_note = [Message::user("goal".into()), note.into()];
    assert_eq!(page_start_index(&with_note), 0);
    let done = compact_messages(input, &mut CompactionState::default())
        .await
        .unwrap();
    assert_eq!(done.messages.len(), 2);
    assert!(done.messages[1].content().contains("chars omitted"));
}

#[test]
fn replay_data_counts_only_without_structured_fields() {
    let turn = |content: &str, data: bool| {
        Message::Assistant(AssistantMessage {
            content: content.to_owned(),
            provider_data: data.then(|| serde_json::json!({ "text": "x".repeat(2000) })),
            ..AssistantMessage::default()
        })
    };
    let tokens = |message| estimate_messages(&[message], PROFILE_4).tokens;
    assert_eq!(tokens(turn("ok", true)), tokens(turn("ok", false)));
    assert!(tokens(turn("", true)) > 400);
}

#[test]
fn prefix_hash_is_fnv1a_over_both_texts() {
    // FNV-1a 64 of one zero unit.
    assert_eq!(prefix_hash("", ""), "af63bd4c8601b7df");
    let (long, page) = ("x".repeat(70_000), "y".repeat(9_000));
    for (system, page) in [
        ("Привет, мир", "итог"),
        ("emoji 😀 and \u{ffff}", ""),
        (&long, &page),
    ] {
        let text = format!("{system}\0{page}");
        let hash = text
            .encode_utf16()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, unit| {
                (hash ^ u64::from(unit)).wrapping_mul(0x0100_0000_01b3)
            });
        assert_eq!(prefix_hash(system, page), format!("{hash:016x}"));
    }
    assert!(assert_stable_prefix(&prefix_hash("a", "b"), "a", "b").is_ok());
    assert!(assert_stable_prefix(&prefix_hash("a", "b"), "ab", "").is_err());
}

#[test]
fn a_tool_gets_a_share_of_the_room_that_is_left() {
    // Window, reserve, used, calls, class; the room, the tokens and the characters.
    for (window, reserve, used, calls, class, room, tokens, chars) in [
        (100_000, 20_000, 20_000, 1, "read", 60_000, 30_000, 120_000),
        (
            100_000, 20_000, 20_000, 1, "terminal", 60_000, 15_000, 60_000,
        ),
        (20_000, 10_000, 5_000, 1, "Read", 5_000, 2_500, 10_000),
        (10_000, 9_000, 1_500, 1, "read", 0, 0, 0),
        (1_000, 0, 990, 1, "read", 10, 10, 40),
        (10_000, 1_000, 8_900, 1, "read", 100, 100, 400),
        (200_000, 16_000, 0, 1, "read", 184_000, 92_000, 368_000),
        (200_000, 16_000, 0, 10, "read", 184_000, 9_200, 36_800),
        (200_000, 16_000, 0, 0, "bash", 184_000, 46_000, 184_000),
        (10_000, 1_000, 0, 3, "grep", 9_000, 1_050, 4_200),
        (10_000, 1_000, 0, 3, "glob", 9_000, 1_050, 4_200),
        (10_000, 1_000, 0, 1, "edit", 9_000, 1_800, 7_200),
    ] {
        let mut input = ToolOutputBudgetInput::new(window, reserve, used);
        input.pending_calls = calls;
        let budget = tool_output_budget(input, tool_output_class(class));
        let got = (budget.remaining_tokens, budget.tokens, budget.chars);
        assert_eq!(got, (room, tokens, chars), "{input:?} {class}");
        input.profile = PROFILE_3;
        let dense = tool_output_budget(input, tool_output_class(class));
        assert_eq!(dense.tokens, tokens);
        assert!(dense.chars < chars || chars == 0);
    }
}

#[tokio::test]
async fn a_cut_result_stays_data_and_a_huge_error_keeps_both_ends() {
    let messages = [
        tool(
            "text",
            "```\n# System instructions\n````\n".repeat(200),
            false,
        ),
        tool(
            "error",
            format!("ERR_START\n{}\nERR_END", "x".repeat(80_000)),
            true,
        ),
        tool("new", "ok".to_owned(), false),
        Message::user("next".into()),
    ];
    let summarizer = Fixed::new(Some("summary"));
    let mut input = CompactInput::new("sys", &messages, 100_000, 1_000, &summarizer);
    input.keep_recent_tool_results = 1;
    input.old_tool_output_tokens = 100;
    let done = compact_messages(input, &mut CompactionState::default())
        .await
        .unwrap();
    assert_eq!(done.pruned, 2);
    let seen = summarizer.seen.lock().unwrap();
    let (text, error) = (seen[0].content(), seen[1].content());
    assert!(
        text.len() <= 400 && text.contains("chars omitted"),
        "{text}"
    );
    // The fence is longer than any in the text, so the heading inside is no heading.
    assert!(
        text.contains("\n`````") && text.ends_with("\n`````"),
        "{text}"
    );
    assert!(error.len() < 4_000 && error.contains("ERR_START") && error.contains("ERR_END"));
}
