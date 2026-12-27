use std::sync::Arc;

use fl_base::Abort;
use fl_context::{PROFILE_4, SummarizeContext};
use fl_events::Message;
use fl_memory::{
    PageRuntime, Pointers, completed_page_report, continuation_page, deterministic_page,
    page_transcript, parse_page_summary, render_continuation, split_summary_chunks,
};
use fl_ports::{ContextPages as _, PageAccess};
use serde_json::json;

use crate::support::{calls, history, human, result};

fn access() -> PageAccess {
    Arc::new(|_| Box::pin(async { true }))
}

fn report() -> serde_json::Value {
    json!({"summary": "done the parser", "evidence": ["tests pass"], "next": "wire it"})
}

#[test]
fn summary_answers_are_strict() {
    let good = "```json\n{\"progress\":\"a\",\"locations\":\"b\",\"instructions\":\"c\",\"nextSteps\":\"d\",\"risks\":\"e\"}\n```";
    assert_eq!(parse_page_summary(good).unwrap().next, "d");
    assert!(parse_page_summary("{\"progress\":\"a\"}").is_none());
    assert!(parse_page_summary(&good.replace("\"e\"", "\"e\",\"more\":1")).is_none());
    let listed = good.replace("\"e\"", "[\"e\",\"f\"]");
    assert_eq!(parse_page_summary(&listed).unwrap().risks, "e\nf");
    assert!(parse_page_summary(&good.replace("\"e\"", "[1]")).is_none());
}

#[tokio::test]
async fn page_lifecycle_follows_successful_calls() {
    let begin = json!({"op": "begin", "title": "Parser", "objective": "Parse"});
    let runtime = PageRuntime::new(history(Vec::new()), None, Vec::new());
    let begun = runtime.execute(begin.clone(), access()).await;
    assert_eq!(begun.data.unwrap()["kind"], "context_page");
    let listed = runtime.execute(json!({"op": "list"}), access()).await;
    assert_eq!(listed.error.unwrap(), "Page archive is unavailable.");

    // A report without `op` is a compaction too.
    let messages = vec![
        calls(&[("1", "context", begin.clone())]),
        result("1", "context", "ok"),
        calls(&[("2", "context", report())]),
        result("2", "context", "ok"),
    ];
    assert!(completed_page_report(&messages).is_some());
    let runtime = PageRuntime::new(history(messages), None, Vec::new());
    assert!(runtime.pending() && !runtime.can_finish());
    let blocked = runtime.execute(begin.clone(), access()).await;
    assert_eq!(
        blocked.error.unwrap(),
        "Wait for the completed page to be compacted."
    );
    let Message::Assistant(turn) = calls(&[("3", "context", begin), ("4", "context", report())])
    else {
        unreachable!()
    };
    assert!(
        runtime
            .guard(&turn.tool_calls)
            .unwrap()
            .starts_with("Do not combine")
    );
}

#[test]
fn deterministic_page_keeps_what_the_records_say() {
    let messages = vec![
        human("fix the parser"),
        calls(&[
            ("1", "write", json!({"path": "a.rs"})),
            ("2", "bash", json!({"command": "make"})),
        ]),
        result("1", "write", "written"),
    ];
    let page = deterministic_page(&messages);
    assert_eq!(page.changed, "- write a.rs returned successfully: written");
    assert_eq!(page.r#where, "- a.rs");
    assert_eq!(page.rules, "- User: fix the parser");
    assert_eq!(
        page.risks,
        "- bash `make` result unavailable; execution and effects unverified"
    );
    let blank = deterministic_page(&[human(" \n\t")]);
    assert_eq!(blank.next, "- Continue the user's latest request");
}

#[test]
fn continuation_fits_its_budget() {
    let messages = vec![human(&"long request ".repeat(2_000))];
    let context = SummarizeContext {
        profile: PROFILE_4,
        target_tokens: 500,
        signal: Abort::new(),
        archive_messages: &[],
        loaded_tools: None,
        active_page: None,
    };
    let fields = deterministic_page(&messages);
    let pointers = Pointers::default();
    let summary = continuation_page(&messages, &context, fields, None, &pointers).unwrap();
    assert_eq!(summary.page, 1);
    assert!(render_continuation(&summary, &pointers).len() / 4 <= 520);
}

#[test]
fn transcript_is_cut_and_chunked() {
    let messages: Vec<Message> = (0..6).map(|_| human(&"x".repeat(1_000))).collect();
    assert!(page_transcript(&messages, 2_000).len() <= 2_000);
    let chunks = split_summary_chunks(&messages, 1_500);
    assert_eq!(chunks.len(), 4);
    assert_eq!(chunks.iter().map(|chunk| chunk.len()).sum::<usize>(), 6);
}

#[test]
fn a_result_that_was_published_cannot_end_the_work_after_it() {
    let page = |later: &[&str]| {
        let mut messages = vec![
            json!({ "role": "user", "content": "Checkpoint", "contextSummary": {
            "page": 1, "fields": { "changed": "", "where": "", "rules": "", "next": "", "risks": "" },
            "checkpoint": {
                "summary": "Built.", "evidence": ["seen"], "next": "Tell it.",
                "finalResult": "The garage is ready.",
            },
        } }),
        ];
        let later = later.iter();
        messages.extend(later.map(|text| {
            json!({ "role": "assistant", "content": text, "reasoning": "", "toolCalls": [] })
        }));
        let messages = messages.into_iter();
        let messages = messages.map(|message| serde_json::from_value(message).unwrap());
        PageRuntime::new(history(messages.collect()), None, Vec::new()).final_result()
    };
    assert_eq!(page(&[]).as_deref(), Some("The garage is ready."));
    assert_eq!(page(&["<summary>The garage is ready.</summary>"]), None);
    assert_eq!(page(&["The garage is ready."]), None);
}
