//! Work that starts before its call: reads while the model writes, and the check after an edit.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use fl_events::ToolResult;
use fl_events::approval::{PermissionAction as Action, PermissionPolicy as Policy};
use fl_events::hooks::HookName;
use fl_ports::testing::FakeTool;
use fl_tool_exec::{ShadowVerifier, SpeculativeReadDispatcher};
use serde_json::json;
use tokio::sync::Notify;

use crate::support::{Chat, hooks, mutating, numbered, ok, options, rule, tool};

/// A `read` that counts its runs and marks its file as read.
fn counted(name: &str) -> (FakeTool, Arc<AtomicUsize>) {
    let runs = Arc::new(AtomicUsize::new(0));
    let count = runs.clone();
    let tool = tool(name, move |args, context| {
        let run = count.fetch_add(1, Ordering::SeqCst) + 1;
        async move {
            if let Some(path) = args["path"].as_str() {
                context.reads.record(path, "content");
            }
            ok(format!("run {run}"))
        }
    });
    (tool, runs)
}

fn reading_ahead(chat: &mut Chat) -> Arc<SpeculativeReadDispatcher> {
    chat.execution.parallel_tools = true;
    let ahead = SpeculativeReadDispatcher::create(&chat.execution).unwrap();
    chat.execution.speculative = Some(ahead.clone());
    ahead
}

async fn wait_for(runs: &AtomicUsize, count: usize) {
    while runs.load(Ordering::SeqCst) < count {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test]
async fn a_read_that_started_early_runs_once() {
    let (read, runs) = counted("read");
    let mut chat = Chat::new(vec![read]);
    let ahead = reading_ahead(&mut chat);
    let calls = [("read", json!({ "path": "a.txt" }))];
    ahead.dispatch(&numbered(&calls)[0]);
    wait_for(&runs, 1).await;
    assert_eq!(chat.run(&calls).await[0].result.output, "run 1");
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    assert!(chat.execution.context.reads.was_read("a.txt"));
}

#[tokio::test]
async fn a_read_nobody_got_leaves_no_trace() {
    let (read, runs) = counted("read");
    let mut chat = Chat::new(vec![read]);
    let engine = chat.rules(vec![rule(Action::Read, Policy::Allow)]);
    let ahead = reading_ahead(&mut chat);
    let calls = [
        ("read", json!({ "path": "a.txt" })),
        ("read", json!({ "path": "b.txt" })),
    ];
    for call in numbered(&calls) {
        ahead.dispatch(&call);
    }
    wait_for(&runs, 2).await;
    let reads = chat.execution.context.reads.clone();
    ahead.cancel("call_2");
    assert!(reads.was_read("a.txt") && !reads.was_read("b.txt"));
    // Other rules: the call runs again, and only that counts.
    engine.replace_rules(options(vec![
        rule(Action::Read, Policy::Allow),
        rule(Action::Shell, Policy::Deny),
    ]));
    assert_eq!(chat.run(&calls[..1]).await[0].result.output, "run 3");
    assert!(reads.was_read("a.txt"));
}

#[tokio::test]
async fn only_a_plain_read_that_needs_no_question_starts_early() {
    let (read, runs) = counted("read");
    let (bash, commands) = counted("bash");
    let mut chat = Chat::new(vec![read, mutating(bash)]);
    let engine = chat.rules(vec![rule(Action::Read, Policy::Ask)]);
    let ahead = reading_ahead(&mut chat);
    let calls = numbered(&[
        ("read", json!({ "path": "a.txt" })),
        ("read", json!({ "path": "../outside.txt" })),
        ("read", json!({ "broken": true })),
        ("bash", json!({ "command": "ls" })),
    ]);
    ahead.dispatch(&calls[0]);
    tokio::time::sleep(Duration::from_millis(20)).await;
    engine.replace_rules(options(vec![
        rule(Action::Read, Policy::Allow),
        rule(Action::Shell, Policy::Allow),
        rule(Action::ExternalPath, Policy::Allow),
    ]));
    calls[1..].iter().for_each(|call| ahead.dispatch(call));
    ahead.cancel_all();
    ahead.dispatch(&numbered(&[("read", json!({ "path": "late.txt" }))])[0]);
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(
        (runs.load(Ordering::SeqCst), commands.load(Ordering::SeqCst)),
        (0, 0)
    );

    chat.execution.hooks = Some(hooks(&[HookName::PreToolUse], |_, _| None));
    assert!(SpeculativeReadDispatcher::create(&chat.execution).is_none());
}

#[tokio::test]
async fn a_read_behind_a_change_of_the_same_answer_does_not_start_early() {
    let (read, runs) = counted("read");
    let (edit, edits) = counted("edit");
    let mut chat = Chat::new(vec![read, mutating(edit)]);
    let ahead = reading_ahead(&mut chat);
    let calls = numbered(&[
        ("edit", json!({ "path": "a.txt" })),
        ("read", json!({ "path": "a.txt" })),
    ]);
    calls.iter().for_each(|call| ahead.dispatch(call));
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(
        (runs.load(Ordering::SeqCst), edits.load(Ordering::SeqCst)),
        (0, 0)
    );
}

#[tokio::test]
async fn a_stopped_call_does_not_start_its_early_read_again() {
    let runs = Arc::new(AtomicUsize::new(0));
    let count = runs.clone();
    let read = tool("read", move |_, _| {
        let is_early = count.fetch_add(1, Ordering::SeqCst) == 0;
        async move {
            if is_early {
                std::future::pending::<()>().await;
            }
            ok("again")
        }
    });
    let mut chat = Chat::new(vec![read]);
    let ahead = reading_ahead(&mut chat);
    let calls = [("read", json!({ "path": "a.txt" }))];
    ahead.dispatch(&numbered(&calls)[0]);
    wait_for(&runs, 1).await;
    let run = chat.start(&calls);
    tokio::time::sleep(Duration::from_millis(20)).await;
    chat.execution.context.signal.cancel();
    assert!(!run.await.unwrap()[0].result.ok);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

const CHECK: &str = "bun test";

/// A `bash` that waits for `finish` and then exits with a code.
fn check(finish: Arc<Notify>, stopped: Arc<AtomicBool>) -> (FakeTool, Arc<AtomicUsize>) {
    let runs = Arc::new(AtomicUsize::new(0));
    let count = runs.clone();
    let bash = tool("bash", move |_, context| {
        let run = count.fetch_add(1, Ordering::SeqCst) + 1;
        let (finish, stopped) = (finish.clone(), stopped.clone());
        async move {
            tokio::select! {
                () = finish.notified() => {}
                _ = context.signal.cancelled() => stopped.store(true, Ordering::SeqCst),
            }
            let data = json!({ "kind": "terminal", "exitCode": 0 });
            ToolResult {
                data: Some(data),
                ..ok(format!("run {run}"))
            }
        }
    });
    (mutating(bash), runs)
}

#[tokio::test]
async fn the_check_after_an_edit_answers_one_equal_command() {
    let (finish, stopped) = (Arc::new(Notify::new()), Arc::new(AtomicBool::new(false)));
    let (bash, runs) = check(finish.clone(), stopped.clone());
    let mut chat = Chat::new(vec![bash]);
    let verifier = ShadowVerifier::new(&chat.execution, CHECK);
    chat.execution.shadow_verifier = Some(verifier.clone());

    verifier.on_mutation();
    wait_for(&runs, 1).await;
    // The edit after it makes the first check worthless.
    verifier.on_mutation();
    wait_for(&runs, 2).await;
    while !stopped.load(Ordering::SeqCst) {
        tokio::task::yield_now().await;
    }
    finish.notify_one();
    let result = chat.one("bash", json!({ "command": " bun  test " })).await;
    assert_eq!((result.output.as_str(), result.ok), ("run 2", true));
    assert_eq!(result.data.unwrap()["shadowSpeculative"], true);
    // It was used, so the next one runs.
    finish.notify_one();
    assert_eq!(
        chat.one("bash", json!({ "command": CHECK })).await.output,
        "run 3"
    );
}

#[tokio::test]
async fn a_check_needs_the_same_command_and_the_permission_of_a_call() {
    let (finish, stopped) = (Arc::new(Notify::new()), Arc::new(AtomicBool::new(false)));
    let (bash, runs) = check(finish.clone(), stopped.clone());
    let mut chat = Chat::new(vec![bash]);
    let verifier = ShadowVerifier::new(&chat.execution, CHECK);
    chat.execution.shadow_verifier = Some(verifier.clone());
    verifier.on_mutation();
    wait_for(&runs, 1).await;
    let run = chat.start(&[("bash", json!({ "command": CHECK, "cwd": "sub" }))]);
    wait_for(&runs, 2).await;
    verifier.dispose();
    while !stopped.load(Ordering::SeqCst) {
        tokio::task::yield_now().await;
    }
    finish.notify_one();
    assert_eq!(run.await.unwrap()[0].result.output, "run 2");

    chat.rules(vec![rule(Action::Shell, Policy::Ask)]);
    ShadowVerifier::new(&chat.execution, CHECK).on_mutation();
    let verifier = ShadowVerifier::new(&chat.execution, CHECK);
    verifier.on_mutation();
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(runs.load(Ordering::SeqCst), 2);
}
