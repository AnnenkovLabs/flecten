//! The calls of one answer: their order and how they end.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use fl_base::{Abort, Error};
use fl_events::{EventKind, ToolResult};
use fl_ports::testing::FakeTool;
use fl_tool_exec::execute_calls;
use serde_json::json;

use crate::registry::Registry;
use crate::support::{Chat, error, mutating, numbered, ok, recording, tool};

/// A tool that tells how many of its calls ran at once at most.
fn crowded(name: &str) -> (FakeTool, Arc<AtomicUsize>) {
    let (running, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let peak = most.clone();
    let tool = tool(name, move |_, _| {
        let (running, most) = (running.clone(), most.clone());
        async move {
            most.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            for _ in 0..20 {
                tokio::task::yield_now().await;
            }
            running.fetch_sub(1, Ordering::SeqCst);
            ok("done")
        }
    });
    (tool, peak)
}

#[tokio::test]
async fn reads_run_together_only_where_that_is_allowed() {
    for (parallel, most) in [(true, 3), (false, 1)] {
        let (read, peak) = crowded("read");
        let mut chat = Chat::new(vec![read]);
        chat.execution.parallel_tools = parallel;
        let calls = [
            ("read", json!({})),
            ("read", json!({})),
            ("read", json!({})),
        ];
        let results = chat.run(&calls).await;
        assert_eq!((results.len(), peak.load(Ordering::SeqCst)), (3, most));
    }
}

#[tokio::test]
async fn a_read_and_a_change_of_one_answer_keep_their_order() {
    let file = Arc::new(Mutex::new("old"));
    let (written, read) = (file.clone(), file.clone());
    let edit = tool("edit", move |args, _| {
        let file = written.clone();
        async move {
            for _ in 0..20 {
                tokio::task::yield_now().await;
            }
            *file.lock().unwrap() = if args["path"] == "a" { "new" } else { "newer" };
            ok("edited")
        }
    });
    let read = tool("read", move |_, _| {
        let file = read.clone();
        async move {
            tokio::task::yield_now().await;
            ok(*file.lock().unwrap())
        }
    });
    let mut chat = Chat::new(vec![mutating(edit), read]);
    chat.execution.parallel_tools = true;
    let results = chat
        .run(&[
            ("edit", json!({ "path": "a" })),
            ("read", json!({})),
            ("edit", json!({ "path": "b" })),
        ])
        .await;
    assert_eq!(results[1].result.output, "new");
    assert_eq!(*file.lock().unwrap(), "newer");
}

#[tokio::test]
async fn a_page_begins_before_the_work_and_its_failure_stops_the_work() {
    let begins = |is_begun: bool| {
        tool("context", move |_, _| async move {
            ToolResult {
                ok: is_begun,
                ..ok("page")
            }
        })
    };
    let calls = [
        ("context", json!({ "op": "begin" })),
        ("read", json!({})),
        ("read", json!({})),
    ];
    for ok in [true, false] {
        let (read, peak) = crowded("read");
        let mut chat = Chat::new(vec![begins(ok), read]);
        chat.execution.parallel_tools = true;
        let results = chat.run(&calls).await;
        assert_eq!(results.len(), 3);
        assert_eq!(peak.load(Ordering::SeqCst), if ok { 2 } else { 0 });
        if !ok {
            assert_eq!(
                error(&results[2].result),
                "Start one small logical page with context begin before using work tools."
            );
        }
    }
}

#[tokio::test]
async fn work_ends_alone_and_after_every_criterion() {
    let (done, ran) = recording("done");
    let mut chat = Chat::new(vec![done, FakeTool::new("read", "content")]);
    let results = chat.run(&[("read", json!({})), ("done", json!({}))]).await;
    assert_eq!(
        error(&results[1].result),
        "Call done alone, after all other tool results have been inspected."
    );
    chat.execution.remaining_criteria = Some(Arc::new(|| vec!["Tests pass".into(), "Docs".into()]));
    let result = chat.one("done", json!({})).await;
    assert_eq!(
        error(&result),
        "Cannot finish while work remains:\n- Tests pass\n- Docs"
    );
    assert!(ran.lock().unwrap().is_empty());
    chat.execution.remaining_criteria = Some(Arc::new(Vec::new));
    assert!(chat.one("done", json!({})).await.ok);
}

#[tokio::test]
async fn refused_arguments_are_told_apart_and_their_tool_loads_after_the_batch() {
    let mut registry = Registry::new(vec![
        FakeTool::new("read", "content"),
        FakeTool::new("browser", "page"),
    ]);
    registry.waiting.insert("browser".into());
    let registry = Arc::new(registry);
    let chat = Chat::with(registry.clone());
    let results = chat
        .run(&[
            ("read", json!({ "broken": true })),
            ("browser", json!({})),
            ("read", json!({})),
        ])
        .await;
    let rejected: Vec<bool> = results.iter().map(|call| call.rejected_input).collect();
    assert_eq!(rejected, [true, false, false]);
    let refused = registry.refused.lock().unwrap().clone();
    assert_eq!(refused, ["read has broken arguments", "browser waits"]);
}

#[tokio::test]
async fn a_stopped_run_starts_nothing() {
    let (bash, ran) = recording("bash");
    let mut chat = Chat::new(vec![mutating(bash)]);
    let stop = Abort::new();
    chat.execution.stop_signal = Some(stop.clone());
    stop.cancel();
    let result = chat.one("bash", json!({ "command": "ls" })).await;
    assert_eq!(
        error(&result),
        "Run stopped by the user before this call started."
    );
    assert_eq!(
        result.data.unwrap(),
        json!({ "errorKind": "aborted", "aborted": true })
    );
    assert!(ran.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_call_starts_only_after_the_journal_knows_it() {
    let order = Arc::<Mutex<Vec<&str>>>::default();
    let (written, ran) = (order.clone(), order.clone());
    let read = tool("read", move |_, _| {
        ran.lock().unwrap().push("ran");
        async { ok("") }
    });
    let mut chat = Chat::new(vec![read]);
    chat.execution.persist_tool_start = Some(Arc::new(move || {
        written.lock().unwrap().push("written");
        Box::pin(async { Ok(()) })
    }));
    chat.one("read", json!({})).await;
    assert_eq!(*order.lock().unwrap(), ["written", "ran"]);

    // A journal that cannot be written ends the run, with every started call finished.
    chat.execution.persist_tool_start = Some(Arc::new(|| {
        Box::pin(async { Err(Error::internal("disk full")) })
    }));
    let calls = numbered(&[("read", json!({})), ("read", json!({}))]);
    let batch = execute_calls(calls, chat.execution.clone()).await;
    assert_eq!(batch.failure.unwrap().message, "disk full");
    assert_eq!((batch.results.len(), order.lock().unwrap().len()), (1, 2));
}

#[tokio::test]
async fn events_name_the_tool_the_model_meant() {
    let chat = Chat::new(vec![FakeTool::new("read", "content")]);
    chat.one("Read", json!({ "path": "a.txt" })).await;
    let events = chat.events.lock().unwrap();
    let names: Vec<&str> = events
        .iter()
        .filter_map(|event| match event {
            EventKind::ToolStarted { call } | EventKind::ToolFinished { call, .. } => {
                Some(call.name.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(names, ["read", "read"]);
}
