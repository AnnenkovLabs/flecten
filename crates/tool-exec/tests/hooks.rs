//! Hooks around the calls.

use fl_events::EventKind;
use fl_events::ToolResult;
use fl_events::hooks::{HookName, HookOutcome, SubagentPhase};
use fl_ports::testing::FakeTool;
use serde_json::json;

use crate::support::{Chat, error, hooks, recording, tool};

fn blocked(reason: Option<&str>) -> Option<HookOutcome> {
    Some(HookOutcome {
        blocked: true,
        reason: reason.map(str::to_owned),
        context: vec!["See the rules".into()],
        ..HookOutcome::default()
    })
}

#[tokio::test]
async fn a_hook_can_stop_the_whole_batch() {
    let (read, ran) = recording("read");
    let mut chat = Chat::new(vec![read]);
    let runner = hooks(&[HookName::ToolBatch], |_, _| blocked(None));
    chat.execution.hooks = Some(runner.clone());
    chat.execution.parallel_tools = true;
    let calls = [
        ("Read", json!({ "path": "a" })),
        ("read", json!({ "broken": true })),
    ];
    let results = chat.run(&calls).await;
    assert!(
        results
            .iter()
            .all(|call| error(&call.result) == "Tool batch denied by hook")
    );
    assert!(ran.lock().unwrap().is_empty());
    let seen = runner.seen.lock().unwrap();
    let batch = json!({ "tools": [{ "name": "read", "args": { "path": "a" } }], "parallel": true });
    assert_eq!(seen[0].1["toolBatch"], batch);
}

#[tokio::test]
async fn a_hook_can_refuse_a_call_and_say_why() {
    let (read, ran) = recording("read");
    let mut chat = Chat::new(vec![read]);
    chat.execution.hooks = Some(hooks(&[HookName::PreToolUse], |_, _| {
        blocked(Some("off limits"))
    }));
    let result = chat.one("read", json!({})).await;
    assert_eq!(error(&result), "Blocked by hook: off limits");
    assert_eq!(
        result.data.unwrap(),
        json!({ "kind": "hook", "event": "preToolUse" })
    );
    assert!(result.output.contains("See the rules"));
    assert!(ran.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_hook_can_change_the_arguments_and_the_output() {
    let (read, ran) = recording("read");
    let mut chat = Chat::new(vec![read]);
    let runner = hooks(
        &[HookName::PreToolUse, HookName::PostToolUse],
        |event, input| {
            Some(match event {
                HookName::PreToolUse => HookOutcome {
                    updated_input: json!({ "path": "b.txt" }).as_object().cloned(),
                    ..HookOutcome::default()
                },
                _ => {
                    assert_eq!(input.tool_output.as_deref(), Some("ran"));
                    HookOutcome {
                        updated_output: Some("shorter".into()),
                        context: vec!["Checked".into()],
                        ..HookOutcome::default()
                    }
                }
            })
        },
    );
    chat.execution.hooks = Some(runner);
    let result = chat.one("read", json!({ "path": "a.txt" })).await;
    assert_eq!(*ran.lock().unwrap(), [json!({ "path": "b.txt" })]);
    assert!(result.output.starts_with("shorter\n\n"));
    assert!(result.output.contains("Hook context") && result.output.contains("Checked"));
}

#[tokio::test]
async fn hooks_after_a_failure_get_its_error() {
    let failing = tool("read", |_, _| async {
        ToolResult {
            error: Some("no such file".into()),
            ..ToolResult::default()
        }
    });
    let mut chat = Chat::new(vec![failing]);
    let runner = hooks(
        &[HookName::PostToolUse, HookName::PostToolUseFailure],
        |_, _| None,
    );
    chat.execution.hooks = Some(runner.clone());
    chat.one("read", json!({})).await;
    let seen = runner.seen.lock().unwrap();
    let events: Vec<HookName> = seen.iter().map(|(event, _)| *event).collect();
    assert_eq!(
        events,
        [HookName::PostToolUse, HookName::PostToolUseFailure]
    );
    assert_eq!(
        (&seen[1].1["toolError"], &seen[1].1["toolOk"]),
        (&json!("no such file"), &json!(false))
    );
}

#[tokio::test]
async fn hooks_watch_a_subagent_from_start_to_end() {
    let mut chat = Chat::new(vec![FakeTool::new("task", "report")]);
    let runner = hooks(&[HookName::Subagent], |_, input| {
        let phase = input.subagent.as_ref().unwrap().phase;
        let stops = input.subagent.as_ref().unwrap().agent == "blocked";
        (phase == SubagentPhase::Start && stops).then(|| blocked(None).unwrap())
    });
    chat.execution.hooks = Some(runner.clone());
    chat.one("task", json!({ "agent": "explore", "prompt": "Look" }))
        .await;
    chat.one("task", json!({ "operation": "list" })).await;
    let result = chat.one("task", json!({ "agent": "blocked" })).await;
    assert_eq!(error(&result), "Subagent denied by hook");
    let seen = runner.seen.lock().unwrap();
    let phases: Vec<_> = seen
        .iter()
        .map(|(_, input)| input["subagent"].clone())
        .collect();
    assert_eq!(
        phases,
        [
            json!({ "agent": "explore", "phase": "start", "task": "Look" }),
            json!({ "agent": "explore", "phase": "stop", "output": "report", "ok": true }),
            json!({ "agent": "blocked", "phase": "start" }),
        ]
    );
}

#[tokio::test]
async fn hooks_of_a_call_are_shown() {
    let mut chat = Chat::new(vec![FakeTool::new("read", "content")]);
    chat.execution.hooks = Some(hooks(&[HookName::PostToolUse], |_, _| {
        Some(HookOutcome {
            runs: vec![crate::support::hook_run()],
            ..HookOutcome::default()
        })
    }));
    chat.one("read", json!({})).await;
    let events = chat.events.lock().unwrap();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, EventKind::HookFinished { .. }))
    );
}
