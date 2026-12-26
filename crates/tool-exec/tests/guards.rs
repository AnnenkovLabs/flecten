//! What a run that goes in circles is told.

use std::sync::{Arc, Mutex};

use fl_events::{EventKind, ToolCall, ToolResult};
use fl_ports::StuckKind;
use fl_ports::testing::FakeTool;
use fl_tool_exec::{CommandRepeatTracker, HARD_FAILURE_REPEAT_LIMIT, RunGuards};
use serde_json::{Value, json};

use crate::registry::Registry;
use crate::support::{Chat, numbered, ok};

fn call(name: &str, args: Value) -> ToolCall {
    numbered(&[(name, args)]).remove(0)
}

fn failed(error: &str) -> ToolResult {
    ToolResult {
        error: Some(error.into()),
        ..ToolResult::default()
    }
}

/// Exits with a code, as `bash` tells it.
fn exited(code: i64) -> ToolResult {
    ToolResult {
        data: Some(json!({ "exitCode": code })),
        ..failed("Command exited")
    }
}

/// The kinds found while the same calls repeat.
fn kinds(rounds: usize, calls: &[(ToolCall, ToolResult)]) -> Vec<(usize, StuckKind)> {
    let mut tracker = CommandRepeatTracker::default();
    let mut found = Vec::new();
    for round in 1..=rounds {
        for (call, result) in calls {
            if let Some(hit) = tracker.observe(call, result) {
                found.push((round, hit.kind));
            }
        }
    }
    found
}

#[test]
fn finds_a_command_that_fails_the_same_way() {
    let command = call("bash", json!({ "command": "bun test" }));
    let spaced = call("bash", json!({ "command": " bun test " }));
    let found = kinds(2, &[(command.clone(), exited(1)), (spaced, exited(1))]);
    assert_eq!(found.first(), Some(&(2, StuckKind::ShellRepeat)));
    assert!(
        kinds(
            3,
            &[(command.clone(), exited(1)), (command.clone(), ok("ok"))]
        )
        .is_empty()
    );

    let other = [(command.clone(), exited(1)), (command.clone(), exited(2))];
    assert!(
        kinds(2, &other)
            .iter()
            .all(|hit| hit.1 != StuckKind::ShellRepeat)
    );

    let mut tracker = CommandRepeatTracker::default();
    let last = (0..HARD_FAILURE_REPEAT_LIMIT)
        .filter_map(|_| tracker.observe(&command, &exited(2)))
        .last()
        .unwrap();
    assert!(last.abort && last.notice.contains('2'));
    assert_eq!(last.count, HARD_FAILURE_REPEAT_LIMIT);
}

#[test]
fn finds_a_refused_command_without_an_exit_code() {
    let command = call("bash", json!({ "command": "rm -rf /" }));
    let found = kinds(3, &[(command, failed("User denied this tool call."))]);
    assert_eq!(found, [(3, StuckKind::ToolErrorRepeat)]);
}

#[test]
fn finds_reads_and_polls_without_news() {
    let read = call("read", json!({ "path": "a.txt" }));
    assert_eq!(kinds(3, &[(read, ok("a"))]), [(3, StuckKind::ReadRepeat)]);
    for poll in [
        call("jobs", json!({ "operation": "status", "id": "1" })),
        call("bash", json!({ "op": "read", "id": "1" })),
    ] {
        assert_eq!(
            kinds(4, &[(poll, ok("same"))]),
            [(4, StuckKind::PollRepeat)]
        );
    }
    let silent = ToolResult {
        data: Some(json!({ "exitCode": 0 })),
        ..ok("")
    };
    let command = call("bash", json!({ "command": "true" }));
    assert_eq!(kinds(4, &[(command, silent)]), [(4, StuckKind::PollRepeat)]);
    // News in the middle of a long output counts.
    let mut tracker = CommandRepeatTracker::default();
    let poll = call("jobs", json!({ "operation": "output", "id": "1" }));
    for step in 0..9 {
        let output = format!("{}{step}{}", "a".repeat(300), "b".repeat(300));
        assert!(tracker.observe(&poll, &ok(output)).is_none());
    }
}

#[test]
fn finds_two_calls_in_turn() {
    let failing = [
        (call("edit", json!({ "path": "a" })), failed("no match")),
        (call("edit", json!({ "path": "b" })), failed("no match")),
    ];
    let found = kinds(6, &failing);
    assert_eq!(
        found.first().map(|hit| hit.1),
        Some(StuckKind::OscillatingCycle)
    );
    let reading = [
        (call("grep", json!({ "pattern": "a" })), ok("1")),
        (call("grep", json!({ "pattern": "b" })), ok("2")),
    ];
    let found = kinds(6, &reading);
    assert_eq!(
        found.first().map(|hit| hit.1),
        Some(StuckKind::OscillatingCycle)
    );
}

#[tokio::test]
async fn an_edit_that_brings_a_file_back_is_a_ping_pong() {
    let chat = Chat::new(Vec::new());
    let told = Arc::<Mutex<Vec<Option<StuckKind>>>>::default();
    let log = told.clone();
    let mut guards = RunGuards::new(
        chat.root.as_path().into(),
        &Registry::new(Vec::new()),
        false,
        Some(Arc::new(move |kind| log.lock().unwrap().push(kind))),
        chat.execution.emit.clone(),
    );
    let mut notices = Vec::new();
    for content in ["A", "B", "A"] {
        std::fs::write(chat.root.join("a.txt"), content).unwrap();
        let edit = call("edit", json!({ "path": "a.txt", "newText": content }));
        notices.push(guards.observe(&edit, ok("edited")).await.notice);
    }
    assert_eq!(&notices[..2], [None, None]);
    assert!(notices[2].as_deref().unwrap().contains("ping-pong"));
    assert_eq!(
        *told.lock().unwrap(),
        [None, None, Some(StuckKind::EditPingPong)]
    );
    assert!(matches!(
        chat.events.lock().unwrap()[..],
        [EventKind::GuardStuck]
    ));
    assert!(guards.fatal_stuck().is_none());
}

#[tokio::test]
async fn a_run_that_fails_the_same_way_for_long_ends() {
    let chat = Chat::new(Vec::new());
    let tools = Registry::new(vec![FakeTool::new("batch_exec", "")]);
    let cwd: Arc<std::path::Path> = chat.root.as_path().into();
    let mut guards = RunGuards::new(cwd, &tools, true, None, chat.execution.emit.clone());
    let command = call("bash", json!({ "command": "bun test" }));
    let mut reminders = 0;
    for _ in 0..HARD_FAILURE_REPEAT_LIMIT {
        let result = guards.observe(&command, exited(1)).await;
        let notice = result.notice.unwrap_or_default();
        reminders += usize::from(notice.contains("tool calls in a row failed (bash)"));
    }
    assert_eq!(
        guards.fatal_stuck(),
        Some("Stopped repeated failing bash loop after repeated identical errors.")
    );
    assert_eq!(reminders, 3);
}

#[tokio::test]
async fn a_long_search_is_reminded_of_one_script() {
    let chat = Chat::new(Vec::new());
    let cwd: Arc<std::path::Path> = chat.root.as_path().into();
    for (tool, reminders) in [("batch_exec", 1), ("read", 0)] {
        let tools = Registry::new(vec![FakeTool::new(tool, "")]);
        let mut guards =
            RunGuards::new(cwd.clone(), &tools, true, None, chat.execution.emit.clone());
        let mut found = 0;
        for index in 0..8 {
            let read = call("read", json!({ "path": format!("{index}.txt") }));
            let result = guards.observe(&read, ok(format!("{index}"))).await;
            found += usize::from(result.notice.is_some());
        }
        assert_eq!(found, reminders);
    }
}
