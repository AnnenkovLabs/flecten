//! Work that is announced and not done, and checklists that lose an item.

use std::sync::{Arc, Mutex};

use fl_events::ToolResult;
use fl_ports::LoopStop;
use fl_ports::testing::{FakeTool, Turn};
use fl_prompt::goal::GoalStatus;
use serde_json::{Value, json};

use crate::support::{call, calls, chat, says};

fn look() -> Turn {
    calls(vec![call("1", "look", json!({}))])
}

/// `todo` that keeps the checklist it is given.
fn todo() -> FakeTool {
    let mut tool = FakeTool::new("todo", "");
    tool.answer = Arc::new(|args, _| {
        let data = json!({ "kind": "todo", "op": "write", "items": args["items"] });
        Box::pin(async move {
            Ok(ToolResult {
                data: Some(data),
                ..ToolResult::ok("Saved".to_owned())
            })
        })
    });
    tool
}

fn list(items: &[(&str, &str)]) -> Turn {
    let items = items.iter();
    let items: Vec<Value> = items
        .map(|(content, status)| json!({ "content": content, "status": status }))
        .collect();
    calls(vec![call("1", "todo", json!({ "items": items }))])
}

fn count(reasons: &[String], reason: &str) -> usize {
    reasons.iter().filter(|found| *found == reason).count()
}

#[tokio::test]
async fn an_announcement_after_new_work_is_reminded_again_but_not_forever() {
    let turns = vec![
        look(),
        says("Now I will write feature two."),
        look(),
        says("Next I will write feature three."),
        says("Starting feature three now."),
        look(),
        says("<summary>All three features work.</summary>"),
    ];
    let honest = chat(turns, vec![FakeTool::new("look", "seen")]);
    let result = honest.go().await.unwrap();
    assert_eq!(count(&honest.reasons(), "continue_protocol"), 3);
    assert_eq!(result.stop_reason, LoopStop::Done);
    assert_eq!(result.summary, "All three features work.");

    let turns = (0..30).flat_map(|at| {
        let args = json!({ "at": at });
        [
            calls(vec![call("1", "look", args)]),
            says(&format!("Checked {at}.")),
        ]
    });
    let mut endless = chat(turns.collect(), vec![FakeTool::new("look", "seen")]);
    endless.run.options.max_turns = 60;
    endless.go().await.unwrap();
    let reasons = endless.reasons();
    assert_eq!(count(&reasons, "continue_protocol"), 12);
    assert_eq!(reasons.last().unwrap(), "completion_missing");
}

#[tokio::test]
async fn an_item_that_left_the_checklist_stays_open_until_it_has_a_status() {
    let begun = || list(&[("one", "pending"), ("two", "pending")]);
    let half = || list(&[("one", "completed")]);
    let named = vec![
        begun(),
        half(),
        says("Done."),
        list(&[("two", "cancelled")]),
        says("<summary>Finished one.</summary>"),
    ];
    let forgotten = vec![begun(), half(), says("Done."), says("Done."), says("Done.")];
    let cleared = vec![
        begun(),
        list(&[]),
        says("Done."),
        says("<summary>The plan changed; the fix is one line.</summary>"),
    ];
    let table: [(_, _, GoalStatus, &[&str]); 3] = [
        (named, "done", GoalStatus::Met, &[]),
        (forgotten, "goal_no_progress", GoalStatus::Blocked, &["two"]),
        (cleared, "done", GoalStatus::Met, &[]),
    ];
    for (turns, reason, status, left) in table {
        let requests = turns.len();
        let mut chat = chat(turns, vec![todo()]);
        let goal: Arc<Mutex<_>> = chat.with_goal(&[]);
        chat.go().await.unwrap();
        let reasons = chat.reasons();
        assert_eq!(reasons.last().unwrap(), reason, "{reasons:?}");
        assert_eq!(count(&reasons, "goal_met"), 0);
        assert_eq!(chat.provider.requests().len(), requests);
        let goal = goal.lock().unwrap();
        assert_eq!(
            (goal.status, goal.remaining_criteria()),
            (
                status,
                left.iter()
                    .map(|text| (*text).to_owned())
                    .collect::<Vec<_>>()
            )
        );
    }
}
