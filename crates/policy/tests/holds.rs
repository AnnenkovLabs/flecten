//! What a chat may do while its plan is made or before it moves.

use fl_events::approval::{PermissionAction as Action, PermissionRequest};
use fl_events::event::{Event, EventKind};
use fl_policy::{
    Hold, approved_plan, hold_refusal, is_held, restore_plan_hold, set_approved_plan, set_hold,
};
use serde_json::{Value, json};

use crate::support::args;

fn request(session: &str, action: Action, tool: &str, value: Value) -> PermissionRequest {
    PermissionRequest {
        session_id: Some(session.into()),
        args: args(value),
        ..PermissionRequest::new(action, tool, "/work")
    }
}

#[test]
fn a_plan_lets_reads_and_delegation_through() {
    let chat = "holds-plan";
    let refusal = |action, tool: &str, value| hold_refusal(&request(chat, action, tool, value));
    let bash = |value| refusal(Action::Shell, "bash", value);
    assert_eq!(bash(json!({ "command": "rm x" })), None);
    set_hold(chat, Hold::Plan, true);
    assert!(
        bash(json!({ "command": "rm x" }))
            .unwrap()
            .contains("a plan is being made")
    );
    assert!(refusal(Action::Write, "write", json!({ "path": "a" })).is_some());
    assert_eq!(refusal(Action::Read, "read", json!({ "path": "a" })), None);
    assert_eq!(bash(json!({ "command": "ls | sort" })), None);
    assert_eq!(
        bash(json!({ "command": "ls", "op": "run", "interactive": false })),
        None
    );
    for value in [
        json!({ "command": "ls", "interactive": true }),
        json!({ "command": "ls", "remote": { "host": "x" } }),
        json!({ "command": "ls", "expectedOutputs": ["a"] }),
        json!({ "command": "ls", "op": "start" }),
        json!({}),
    ] {
        assert!(bash(value.clone()).is_some(), "{value}");
    }
    assert_eq!(
        refusal(Action::Shell, "worker", json!({ "operation": "start" })),
        None
    );
    assert!(refusal(Action::Shell, "worker", json!({ "operation": "apply" })).is_some());

    // A connector runs only when its server calls the tool read-only.
    let connector = request(chat, Action::Mcp, "mcp_tracker_issue", json!({}));
    assert!(
        hold_refusal(&connector)
            .unwrap()
            .contains("a plan is being made")
    );
    assert_eq!(
        hold_refusal(&PermissionRequest {
            says_read_only: true,
            ..connector
        }),
        None
    );
    set_hold(chat, Hold::Plan, false);
    assert_eq!(bash(json!({ "command": "rm x" })), None);
}

#[test]
fn a_chat_that_moves_changes_nothing() {
    let chat = "holds-move";
    set_hold(chat, Hold::Move, true);
    set_hold(chat, Hold::Plan, true);
    set_hold(chat, Hold::Plan, false);
    assert!(is_held(chat, Hold::Move) && !is_held(chat, Hold::Plan));
    let refusal = |action, tool: &str, value| hold_refusal(&request(chat, action, tool, value));
    let bash = refusal(Action::Shell, "bash", json!({ "command": "ls" }));
    assert_eq!(
        bash.as_deref(),
        Some(fl_base::prompt!("agent-tools/moving_refusal.md", trim).as_ref())
    );
    assert!(refusal(Action::Shell, "worker", json!({ "operation": "start" })).is_some());
    assert_eq!(refusal(Action::Mcp, "mcp_x", json!({})), None);
    set_hold(chat, Hold::Move, false);
}

#[test]
fn the_last_word_of_the_journal_brings_plan_mode_back() {
    let chat = "holds-journal";
    let event = |active, approved: Option<&str>| {
        let approved = approved.map(str::to_owned);
        Event {
            session_id: chat.into(),
            kind: EventKind::PlanChanged { active, approved },
        }
    };
    restore_plan_hold(chat, &[event(true, None)]);
    assert!(is_held(chat, Hold::Plan));
    restore_plan_hold(chat, &[event(true, None), event(false, Some("plan.md"))]);
    assert!(!is_held(chat, Hold::Plan));
    assert_eq!(approved_plan(chat).as_deref(), Some("plan.md"));
    restore_plan_hold(chat, &[]);
    assert_eq!(approved_plan(chat), None);
    set_approved_plan(chat, Some(""));
    assert_eq!(approved_plan(chat), None);
}
