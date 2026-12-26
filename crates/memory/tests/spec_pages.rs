use std::sync::{Arc, Mutex};

use fl_base::{Abort, Error};
use fl_context::{PROFILE_4, SummarizeContext};
use fl_events::provider::{ModelEvent, StopReason};
use fl_events::{EventKind, Message};
use fl_memory::{PageRuntime, PageWriter, PageWriterOptions, parse_page_summary};
use fl_ports::testing::{ScriptedProvider, Turn};
use fl_ports::{ContextPages as _, PageAccess};
use serde_json::{Value, json};

use crate::support::{calls, history, human, result};

type Events = Arc<Mutex<Vec<EventKind>>>;

fn writer(turns: Vec<Turn>) -> (PageWriter, Arc<ScriptedProvider>, Events) {
    let provider = ScriptedProvider::new(turns);
    let events = Events::default();
    let seen = events.clone();
    let writer = PageWriter::new(
        PageWriterOptions {
            provider: provider.clone(),
            max_output_tokens: 2000,
            context_window: 50_000,
            reasoning: None,
            sink: None,
            memory_checkpoint: None,
            on_event: Some(Arc::new(move |event| seen.lock().unwrap().push(event))),
        },
        0,
    );
    (writer, provider, events)
}

fn context(target_tokens: u64) -> SummarizeContext<'static> {
    SummarizeContext {
        profile: PROFILE_4,
        target_tokens,
        signal: Abort::new(),
        archive_messages: &[],
        loaded_tools: None,
        active_page: None,
    }
}

fn completed(report: &str) -> Vec<Message> {
    let args = json!({
        "op": "complete", "summary": "Two positions verified", "findings": ["Author A"],
        "result": report, "finalResult": report, "evidence": ["comment#17", "comment#24"],
        "openRisks": [], "next": "Deliver this explanation"
    });
    vec![
        human("Explain the positions"),
        calls(&[("close", "context", args)]),
        result("close", "context", "Saved"),
    ]
}

#[test]
fn a_page_needs_all_five_fields_with_content_and_nothing_but_a_fence_around_them() {
    let fields =
        r#"{"progress":"p","locations":"l","instructions":"i","nextSteps":"n","risks":"r"}"#;
    assert!(parse_page_summary(fields).is_some());
    let fenced = format!("Here is the summary:\n```json\n{fields}\n```");
    assert!(parse_page_summary(&fenced).is_some());
    for bad in [
        fields.replace("\"r\"", "\"  \""),
        format!("Summary:\n{fields}"),
    ] {
        assert!(parse_page_summary(&bad).is_none(), "{bad}");
    }
}

#[tokio::test]
async fn a_finished_report_is_the_page_without_a_request() {
    let (writer, provider, _) = writer(Vec::new());
    let report = "PR answer paragraph. ".repeat(100);
    let messages = completed(report.trim());
    writer
        .write(&messages, context(2000), None, None)
        .await
        .unwrap();
    assert!(provider.requests().is_empty());
    let page = writer.last().unwrap();
    assert!(page.markdown.contains("comment#24"));
    let checkpoint = serde_json::to_value(page.context_summary.checkpoint).unwrap();
    assert_eq!(checkpoint["result"], report.trim());
    assert_eq!(checkpoint["finalResult"], report.trim());

    // Without a page on disk an oversized report must not be cut out of the history.
    let huge = completed(&"Exact result. ".repeat(1000));
    let error = writer
        .write(&huge, context(200), None, None)
        .await
        .unwrap_err();
    assert!(error.message.contains("no durable page reference"));
}

#[tokio::test]
async fn a_bad_summary_names_the_field_and_not_the_content() {
    let turn = vec![
        Ok(ModelEvent::Text {
            delta: r#"{"progress":"Private source quotation"}"#.to_owned(),
        }),
        Ok(ModelEvent::Done {
            reason: StopReason::End,
            response: None,
        }),
    ];
    let (writer, provider, events) = writer(vec![turn]);
    writer
        .write(&[human("Keep working")], context(1000), None, None)
        .await
        .unwrap();
    assert!(provider.requests()[0].tools.is_empty());
    let events = events.lock().unwrap();
    let reason = events.iter().find_map(|event| match event {
        EventKind::ContextSummaryFailed { reason, .. } => Some(reason.clone()),
        _ => None,
    });
    assert!(reason.unwrap().contains("locations:invalid_type"));
    let all = format!("{events:?}");
    assert!(!all.contains("Private source quotation"));
}

#[tokio::test]
async fn a_failed_request_leaves_the_cost_unknown_once() {
    let response: Value = json!({
        "protocol": "openai-chat", "status": "failed", "outcome": "incomplete", "frames": 1,
        "invalidFrames": 0, "unsupportedFrames": 0, "textBytes": 0, "reasoningBytes": 0,
        "toolCalls": 0, "usage": "missing", "terminal": false, "durationMs": 1
    });
    let turn = vec![
        Ok(serde_json::from_value(json!({"type": "response", "response": response})).unwrap()),
        Err(Error::invalid("cut off")),
    ];
    let (writer, _, events) = writer(vec![turn]);
    writer
        .write(&[human("Continue")], context(1000), None, None)
        .await
        .unwrap();
    let seen = events.lock().unwrap();
    let names: Vec<&str> = seen.iter().map(EventKind::name).collect();
    let count = |name| names.iter().filter(|found| **found == name).count();
    assert_eq!(count("provider.response"), 1, "{names:?}");
    assert_eq!(count("usage.unavailable"), 1, "{names:?}");
}

fn access() -> PageAccess {
    Arc::new(|_| Box::pin(async { true }))
}

#[tokio::test]
async fn a_blocker_survives_a_restart_and_keeps_the_page_open() {
    let report = json!({
        "op": "block", "summary": "Access is missing.", "evidence": ["No credentials."],
        "next": "Ask the user."
    });
    let active = json!({"page": 1, "activePage": {"title": "Auth", "objective": "Connect."},
        "fields": {"changed": "c", "where": "w", "rules": "r", "next": "n", "risks": "k"}});
    let checkpoint: Message = serde_json::from_value(
        json!({"role": "user", "content": "Continue.", "contextSummary": active}),
    )
    .unwrap();
    let messages = vec![
        checkpoint.clone(),
        calls(&[("b", "context", report)]),
        result("b", "context", "ok"),
    ];
    let restored = PageRuntime::new(history(messages), None, Vec::new());
    assert_eq!(restored.blocked().unwrap().next, "Ask the user.");
    assert_eq!(restored.active().unwrap().title, "Auth");
    assert!(restored.pending() && !restored.can_finish());

    // A restored checkpoint asks for no fake objective before work goes on.
    let fresh = PageRuntime::new(history(vec![checkpoint]), None, vec!["read".to_owned()]);
    let Message::Assistant(turn) = calls(&[
        ("r", "read", json!({"path": "a"})),
        ("w", "write", json!({"path": "b"})),
    ]) else {
        unreachable!()
    };
    assert_eq!(fresh.guard(&turn.tool_calls), None);

    let focus = json!({"op": "compact", "focus": "Keep auth paths"});
    let asked = fresh.execute(focus, access()).await;
    assert_eq!(
        asked.data.unwrap(),
        json!({"kind": "context_page_summarize", "focus": "Keep auth paths"})
    );
}
