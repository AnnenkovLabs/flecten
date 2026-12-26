//! The checks of finished work: the command of the project and the critic of the changes.

use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

use fl_events::event::UsagePurpose;
use fl_events::provider::StopReason;
use fl_events::{EventKind, ToolResult};
use fl_ports::LoopStop;
use fl_ports::testing::{FakeTool, Turn};
use serde_json::{Value, json};

use crate::support::{Chat, answered, call, calls, chat, done, receipt, says, text, writing};

fn git(folder: &Path, args: &[&str]) {
    let mut command = Command::new("git");
    command.args(["-c", "user.name=t", "-c", "user.email=t@example.com"]);
    let output = command.args(args).current_dir(folder).output().unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// `bash` that ends with these codes in a row.
fn bash(codes: Vec<i64>) -> (FakeTool, Arc<Mutex<Vec<Value>>>) {
    let seen = Arc::<Mutex<Vec<Value>>>::default();
    let (log, codes) = (seen.clone(), Mutex::new(codes));
    let mut tool = FakeTool::new("bash", "");
    tool.answer = Arc::new(move |args, _| {
        log.lock().unwrap().push(args);
        let code = codes.lock().unwrap().remove(0);
        Box::pin(async move {
            Ok(ToolResult {
                ok: code == 0,
                output: format!("exit {code}"),
                error: (code != 0).then(|| format!("Command failed with exit code {code}")),
                data: Some(json!({ "exitCode": code })),
                ..ToolResult::default()
            })
        })
    });
    (tool, seen)
}

fn writes(id: &str, lines: usize) -> Turn {
    let content = "let value = 1;\n".repeat(lines);
    calls(vec![call(
        id,
        "write",
        json!({"path": "new.ts", "content": content}),
    )])
}

fn verdict(answer: Value) -> Turn {
    vec![
        text(&answer.to_string()),
        receipt(50, 7),
        done(StopReason::End),
    ]
}

/// A chat in a repository, with the critic on.
fn repository(turns: Vec<Turn>, tools: Vec<FakeTool>) -> Chat {
    let mut tools = tools;
    tools.push(writing());
    let mut chat = chat(turns, tools);
    std::fs::write(chat.folder.join("old.ts"), "old\n").unwrap();
    git(&chat.folder, &["init", "-q"]);
    git(&chat.folder, &["add", "."]);
    git(&chat.folder, &["commit", "-qm", "first"]);
    chat.run.options.critic = true;
    chat
}

#[tokio::test]
async fn the_critic_sees_new_files_and_sends_the_work_back_once() {
    let fail = json!({
        "verdict": "FAIL", "summary": "Not wired",
        "issues": [{"location": "new.ts:1", "detail": "Nothing calls it"}],
    });
    let turns = vec![
        writes("1", 12),
        says("<summary>Done</summary>"),
        verdict(fail),
        says("<summary>Wired</summary>"),
    ];
    let mut chat = repository(turns, vec![]);
    let goal = chat.with_goal(&[]);
    let result = chat.go().await.unwrap();
    assert_eq!(
        (result.stop_reason, result.summary.as_str()),
        (LoopStop::Done, "Wired")
    );
    let requests = chat.provider.requests();
    assert_eq!(requests.len(), 4);
    let asked = requests[2].messages[0].content();
    assert!(
        asked.contains("# Task Requirement\noriginal request"),
        "{asked}"
    );
    assert!(asked.contains("No verification command recorded."));
    assert!(asked.contains("+let value = 1;"), "{asked}");
    let feedback = requests[3].messages.last().unwrap().content();
    assert_eq!(
        feedback,
        "<system-reminder>\nIndependent diff review reported FAIL: Not wired\nAddress these concrete issues and re-verify before completing:\n1. [new.ts:1] Nothing calls it\n</system-reminder>"
    );
    assert_eq!(goal.lock().unwrap().evidence, ["Done", "Wired"]);
    // The tokens of the critic are recorded, but they are not those of the run.
    let is_critic = |event: &&EventKind| matches!(event, EventKind::Usage { purpose: Some(UsagePurpose::SmallTasks), usage, .. } if usage.input == 50);
    assert_eq!(chat.events().iter().filter(is_critic).count(), 1);
    assert_eq!(result.usage.input, 0);
}

#[tokio::test]
async fn a_failed_check_goes_back_to_the_model_without_a_critic() {
    let (bash, seen) = bash(vec![1]);
    let turns = vec![
        writes("1", 1),
        says("<summary>Done</summary>"),
        says("<summary>Fixed</summary>"),
    ];
    let mut chat = repository(turns, vec![bash]);
    chat.run.options.shadow_check_command = Some("bun run check".to_owned());
    let result = chat.go().await.unwrap();
    assert_eq!(result.summary, "Fixed");
    assert_eq!(seen.lock().unwrap()[0]["command"], "bun run check");
    let requests = chat.provider.requests();
    let feedback = requests[2].messages.last().unwrap().content();
    assert_eq!(
        feedback,
        "<system-reminder>\nAutomatic verification (bun run check) failed with exit code 1:\nexit 1\nFix the failures and re-verify.\n</system-reminder>"
    );
    let is_check = |event: &&EventKind| {
        matches!(
            event,
            EventKind::VerificationFinished { exit_code: Some(1) }
        )
    };
    assert_eq!(chat.events().iter().filter(is_check).count(), 1);
}

#[tokio::test]
async fn a_small_checked_change_needs_no_critic() {
    let (bash, _) = bash(vec![0]);
    let turns = vec![writes("1", 1), says("<summary>Done</summary>")];
    let mut chat = repository(turns, vec![bash]);
    chat.run.options.shadow_check_command = Some("bun run check".to_owned());
    let result = chat.go().await.unwrap();
    assert_eq!(
        (result.stop_reason, chat.provider.requests().len()),
        (LoopStop::Done, 2)
    );
}

#[tokio::test]
async fn a_check_before_the_last_change_does_not_count() {
    let (bash, _) = bash(vec![0]);
    let turns = vec![
        calls(vec![call("1", "bash", json!({"command": "bun test"}))]),
        writes("2", 1),
        says("<summary>Done</summary>"),
        verdict(json!({"verdict": "PASS", "summary": "", "issues": []})),
    ];
    let chat = repository(turns, vec![bash]);
    let result = chat.go().await.unwrap();
    assert_eq!(result.stop_reason, LoopStop::Done);
    let requests = chat.provider.requests();
    assert!(
        requests[3].messages[0]
            .content()
            .contains("# Latest Verification\nbash (ok): exit 0")
    );
}

#[tokio::test]
async fn work_without_changes_is_not_checked() {
    let (bash, seen) = bash(vec![]);
    let mut chat = repository(vec![says("<summary>Explained</summary>")], vec![bash]);
    chat.run.options.shadow_check_command = Some("bun run check".to_owned());
    chat.go().await.unwrap();
    assert_eq!(chat.provider.requests().len(), 1);
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_result_says_that_its_arguments_were_repaired() {
    let turns = vec![
        calls(vec![
            call("1", "look", json!({"n": 1, "typo": true})),
            call("2", "look", json!({"n": 2})),
        ]),
        says("<summary>ok</summary>"),
    ];
    let chat = chat(turns, vec![FakeTool::new("look", "seen")]);
    let result = chat.go().await.unwrap();
    let repaired = chat.events().into_iter().filter_map(|event| match event {
        EventKind::ToolFinished { call, result } => Some((call.args, result.repaired)),
        _ => None,
    });
    assert_eq!(
        repaired.collect::<Vec<_>>(),
        [(json!({"n": 1}), Some(true)), (json!({"n": 2}), None)]
    );
    assert_eq!(answered(&result.messages), ["1", "2"]);
}
