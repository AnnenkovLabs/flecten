//! Rules, the questions to the user and what changes while they are open.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fl_events::approval::{
    ApprovalChoice, PermissionAction as Action, PermissionPolicy as Policy, PermissionRule,
};
use fl_events::hooks::{HookName, HookOutcome};
use fl_policy::{Hold, set_hold};
use fl_ports::PermissionEngine;
use fl_ports::testing::FakeTool;
use serde_json::json;

use crate::support::{Chat, User, error, hooks, inbox, mutating, options, recording, rule};

fn asks(action: Action) -> Vec<PermissionRule> {
    vec![rule(action, Policy::Ask)]
}

#[tokio::test]
async fn asks_for_a_destructive_command_even_where_the_shell_is_allowed() {
    let (bash, ran) = recording("bash");
    let mut chat = Chat::new(vec![mutating(bash)]);
    let engine = chat.rules(vec![rule(Action::Shell, Policy::Allow)]);
    let user = chat.user(&engine, |_| ApprovalChoice::Deny);
    chat.one("bash", json!({ "command": "echo hello" })).await;
    assert_eq!(user.questions(), 0);

    let result = chat
        .one("bash", json!({ "command": "git push --force" }))
        .await;
    assert!(
        error(&result).starts_with("User denied this tool call. Do not work around this denial")
    );
    let data = result.data.unwrap();
    assert_eq!(
        (&data["kind"], &data["outcome"]),
        (&json!("permission"), &json!("user"))
    );
    assert_eq!(data["approvalId"], json!(user.asked.lock().unwrap()[0].id));
    assert_eq!(ran.lock().unwrap().len(), 1);
    assert!(engine.pending().is_empty());
}

#[tokio::test]
async fn refuses_a_file_named_by_a_deny_and_changes_nothing() {
    let (write, ran) = recording("write");
    let (patch, patched) = recording("apply_patch");
    let mut chat = Chat::new(vec![mutating(write), mutating(patch)]);
    let private = PermissionRule {
        path_prefix: Some("private".into()),
        ..rule(Action::Write, Policy::Deny)
    };
    chat.rules(vec![rule(Action::Write, Policy::Allow), private]);
    let write = json!({ "path": "private/key.txt", "content": "x" });
    let result = chat.one("write", write).await;
    assert_eq!(result.data.unwrap()["kind"], "permission");
    // Both ends of a move and every section count.
    let moves = "*** Begin Patch\n*** Add File: public.txt\n+hello\n*** Update File: open.txt\n*** Move to: private/open.txt\n@@\n-a\n+b\n*** End Patch";
    let result = chat.one("apply_patch", json!({ "patch": moves })).await;
    assert!(!result.ok);
    assert!(ran.lock().unwrap().is_empty() && patched.lock().unwrap().is_empty());
}

#[tokio::test]
async fn refuses_a_protected_path_of_a_patch_as_the_sandbox() {
    let (patch, patched) = recording("apply_patch");
    let mut chat = Chat::new(vec![mutating(patch)]);
    chat.rules(vec![rule(Action::Write, Policy::Allow)]);
    chat.sandbox();
    let patch =
        "*** Begin Patch\n*** Add File: a.txt\n+a\n*** Add File: .env\n+SECRET=1\n*** End Patch";
    let result = chat.one("apply_patch", json!({ "patch": patch })).await;
    assert_eq!(result.data.unwrap()["kind"], "sandbox");
    assert!(patched.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_call_runs_while_another_one_waits_for_the_user() {
    let read = FakeTool::new("read", "content");
    // This `bash` changes nothing: a read sent after a change waits for it.
    let mut chat = Chat::new(vec![read, FakeTool::new("bash", "done")]);
    let engine = chat.rules(vec![
        rule(Action::Shell, Policy::Ask),
        rule(Action::Read, Policy::Allow),
    ]);
    let user = chat.slow_user(&engine);
    chat.execution.parallel_tools = true;
    let run = chat.start(&[
        ("bash", json!({ "command": "echo hello" })),
        ("read", json!({ "path": "a.txt" })),
    ]);
    user.question.notified().await;
    while !chat.finished().contains(&"call_2".to_owned()) {
        tokio::task::yield_now().await;
    }
    user.answers.as_ref().unwrap().notify_one();
    let results = run.await.unwrap();
    assert_eq!(results[0].result.output, "done");
    assert_eq!(chat.finished(), ["call_2", "call_1"]);
}

#[tokio::test]
async fn cancelling_a_question_ends_the_call_as_cancelled() {
    let mut chat = Chat::new(vec![mutating(FakeTool::new("bash", "done"))]);
    let engine = chat.rules(asks(Action::Shell));
    let user = chat.slow_user(&engine);
    let calls = fl_ports::ToolCalls::default();
    chat.execution.calls = Some(calls.clone());
    let run = chat.start(&[("bash", json!({ "command": "echo hello" }))]);
    user.question.notified().await;
    assert!(calls.cancel("call_1"));
    let result = run.await.unwrap().remove(0).result;
    assert!(error(&result).starts_with("User canceled this tool call; the process was stopped."));
    let data = result.data.unwrap();
    assert_eq!(
        (&data["cancelled"], &data["errorKind"]),
        (&json!(true), &json!("aborted"))
    );
    assert!(engine.pending().is_empty() && calls.running().is_empty());
}

#[tokio::test]
async fn a_rule_that_changes_while_a_question_is_open_ends_the_call() {
    let (bash, ran) = recording("bash");
    let mut chat = Chat::new(vec![mutating(bash)]);
    let engine = chat.rules(asks(Action::Shell));
    let user = chat.slow_user(&engine);
    let run = chat.start(&[("bash", json!({ "command": "echo hello" }))]);
    user.question.notified().await;
    engine.replace_rules(options(vec![rule(Action::Shell, Policy::Deny)]));
    user.answers.as_ref().unwrap().notify_one();
    let result = run.await.unwrap().remove(0).result;
    assert_eq!(error(&result), "bash (shell): denied by rule.");
    assert!(ran.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_file_that_is_closed_while_a_question_is_open_stays_closed() {
    let (write, ran) = recording("write");
    let mut chat = Chat::new(vec![mutating(write)]);
    let engine = chat.rules(asks(Action::Write));
    let open = chat.execution.context.boundary.clone();
    chat.sandbox();
    let closed = std::mem::replace(&mut chat.execution.context.boundary, open.clone());
    let answered = Arc::new(AtomicBool::new(false));
    let now = answered.clone();
    chat.execution.context.security = Some(Arc::new(move || {
        let is_closed = now.load(Ordering::SeqCst);
        if is_closed {
            closed.clone()
        } else {
            open.clone()
        }
    }));
    chat.user(&engine, move |_| {
        answered.store(true, Ordering::SeqCst);
        ApprovalChoice::AllowOnce
    });
    let result = chat
        .one("write", json!({ "path": ".env", "content": "x" }))
        .await;
    assert_eq!(result.data.unwrap()["kind"], "sandbox");
    assert!(ran.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_new_question_after_the_permission_is_not_answered_by_the_old_one() {
    let (edit, ran) = recording("edit");
    let mut chat = Chat::new(vec![mutating(edit)]);
    let engine = chat.rules(vec![rule(Action::Write, Policy::Allow)]);
    // The rules change after the permission, right before the tool would run.
    chat.execution.context.child_inbox = Some(inbox(move || {
        engine.replace_rules(options(asks(Action::Write)));
    }));
    let result = chat.one("edit", json!({ "path": "a.txt" })).await;
    assert_eq!(
        error(&result),
        "Permission settings changed before execution. Request permission again under the current rules."
    );
    assert!(ran.lock().unwrap().is_empty());
}

#[tokio::test]
async fn without_a_user_the_question_becomes_data_for_the_parent() {
    let mut chat = Chat::new(vec![mutating(FakeTool::new("bash", "done"))]);
    let engine = chat.rules(asks(Action::Shell));
    let result = chat.one("bash", json!({ "command": "echo hello" })).await;
    let data = result.data.unwrap();
    assert_eq!(
        (
            &data["kind"],
            &data["action"],
            &data["tool"],
            &data["target"]
        ),
        (
            &json!("approval"),
            &json!("shell"),
            &json!("bash"),
            &json!("echo hello")
        )
    );
    assert_eq!(data["reason"], json!(result.error.unwrap()));
    assert!(engine.pending().is_empty());
}

#[tokio::test]
async fn words_of_the_user_reach_the_model() {
    let mut chat = Chat::new(vec![mutating(FakeTool::new("bash", "done"))]);
    let engine = chat.rules(asks(Action::Shell));
    chat.ask(User::saying(
        &engine,
        ApprovalChoice::AllowOnce,
        "Do it quietly",
    ));
    let result = chat.one("bash", json!({ "command": "echo hello" })).await;
    assert_eq!(
        result.notice.as_deref(),
        Some("User feedback:\nDo it quietly")
    );
    chat.ask(User::saying(
        &engine,
        ApprovalChoice::Deny,
        "Use the test script",
    ));
    let result = chat.one("bash", json!({ "command": "echo again" })).await;
    assert!(error(&result).ends_with("\n\nUser feedback:\nUse the test script"));
}

#[tokio::test]
async fn a_permission_hook_sees_the_final_arguments_and_leaves_no_question() {
    let mut chat = Chat::new(vec![mutating(FakeTool::new("bash", "done"))]);
    let engine = chat.rules(asks(Action::Shell));
    let user = chat.user(&engine, |_| ApprovalChoice::AllowOnce);
    let runner = hooks(&[HookName::Permission], |_, _| {
        Some(HookOutcome {
            blocked: true,
            reason: Some("not today".into()),
            ..HookOutcome::default()
        })
    });
    chat.execution.hooks = Some(runner.clone());
    let result = chat.one("Bash", json!({ "command": "echo hello" })).await;
    assert_eq!(error(&result), "not today");
    let seen = runner.seen.lock().unwrap();
    assert_eq!(seen[0].1["toolName"], "bash");
    assert_eq!(seen[0].1["permission"]["policy"], "ask");
    assert_eq!(seen[0].1["permission"]["target"], "echo hello");
    assert!(engine.pending().is_empty() && user.questions() == 0);
}

#[tokio::test]
async fn an_unknown_tool_asks_nobody() {
    let mut chat = Chat::new(Vec::new());
    let engine = chat.rules(asks(Action::Mcp));
    let user = chat.user(&engine, |_| ApprovalChoice::AllowOnce);
    let results = chat.run(&[("missing", json!({}))]).await;
    assert_eq!(error(&results[0].result), "Unknown tool: missing");
    assert!(results[0].rejected_input && user.questions() == 0);
}

#[tokio::test]
async fn planning_holds_a_change_that_the_rules_allow() {
    let (write, ran) = recording("write");
    let mut chat = Chat::new(vec![mutating(write)]);
    chat.rules(vec![rule(Action::Write, Policy::Allow)]);
    let session = "planning-chat";
    chat.execution.context.session_id = session.into();
    set_hold(session, Hold::Plan, true);
    let result = chat.one("write", json!({ "path": "a.txt" })).await;
    set_hold(session, Hold::Plan, false);
    assert_eq!(result.data.unwrap()["kind"], "permission");
    assert!(ran.lock().unwrap().is_empty());
}
