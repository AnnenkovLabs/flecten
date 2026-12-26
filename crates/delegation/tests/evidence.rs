use fl_delegation::progress::{ProgressObservation as Seen, session_evidence, tool_evidence};
use fl_events::{Event, EventKind, ToolCall, ToolResult};
use fl_proto::task_progress::{TaskAttentionKind, TaskUnit};
use serde_json::{Value, json};

fn seen(name: &str, args: Value, ok: bool, data: Value) -> Option<Seen> {
    tool_evidence(&call(name, args), &result(ok, data))
}

fn call(name: &str, args: Value) -> ToolCall {
    ToolCall {
        id: "call".to_owned(),
        name: name.to_owned(),
        args,
        extra_content: None,
    }
}

fn result(ok: bool, data: Value) -> ToolResult {
    ToolResult {
        ok,
        data: Some(data),
        ..ToolResult::default()
    }
}

#[test]
fn only_a_declared_foreground_command_with_an_exit_code_is_a_check() {
    let check = |args, ok, exit: Value| seen("bash", args, ok, json!({"exitCode": exit}));
    let declared = json!({"command": "bun test", "verification": true});
    assert_eq!(
        check(declared.clone(), true, json!(0)),
        Some(Seen::Checked { passed: true })
    );
    assert_eq!(
        check(declared, false, json!(1)),
        Some(Seen::Checked { passed: false })
    );
    assert_eq!(
        check(json!({"command": "bun test"}), true, json!(0)),
        Some(Seen::Activity)
    );
    assert_eq!(
        check(json!({"command": "bun test"}), false, json!(1)),
        Some(Seen::ToolFailed)
    );
    let background = json!({"command": "x", "background": true, "verification": true});
    assert_eq!(check(background, true, json!(0)), None);
    assert_eq!(
        check(json!({"command": "x"}), true, Value::Null),
        None,
        "it still runs"
    );
    let verified = json!({"exitCode": 0, "verifiedOutputs": ["a.png"]});
    assert_eq!(
        seen("terminal", json!({}), true, verified),
        Some(Seen::Checked { passed: true })
    );
}

#[test]
fn a_command_that_changed_files_is_an_edit_whatever_way_it_ran() {
    let data = json!({"exitCode": 0, "checkpoint": {"files": 2}});
    let edit = Some(Seen::Edited { paths: Vec::new() });
    assert_eq!(
        seen("bash", json!({"background": true}), true, data.clone()),
        edit
    );
    assert_eq!(seen("bash", json!({}), true, data), edit);
    let unchanged = json!({"checkpoint": {"files": 0}});
    assert_eq!(
        seen("bash", json!({"background": true}), true, unchanged),
        None
    );
}

#[test]
fn bookkeeping_and_cancelled_calls_say_nothing() {
    for name in ["done", "task", "memory", "ask"] {
        assert_eq!(seen(name, json!({}), true, Value::Null), None);
    }
    assert_eq!(
        seen("read", json!({}), false, json!({"aborted": true})),
        None
    );
    assert_eq!(
        seen("read", json!({}), false, Value::Null),
        Some(Seen::ToolFailed)
    );
}

#[test]
fn a_checklist_is_a_plan_with_its_current_step() {
    let items = json!([
        {"content": "One", "status": "completed"},
        {"content": "Two", "status": "pending"},
        {"content": "Three", "status": "in_progress"},
        {"content": "Four", "status": "cancelled"},
    ]);
    let plan = seen(
        "todo",
        json!({}),
        true,
        json!({"kind": "todo", "items": items}),
    );
    let step = Some("Three".to_owned());
    let expected = Seen::Planned {
        completed: 1,
        remaining: 2,
        step,
        unit: TaskUnit::Steps,
    };
    assert_eq!(plan, Some(expected));
    assert_eq!(
        seen(
            "todo",
            json!({}),
            true,
            json!({"kind": "todo", "items": [1]})
        ),
        None
    );
}

#[test]
fn only_an_edit_of_a_subagent_counts_for_the_task() {
    let from_child = |name: &str| {
        let result = Box::new(result(true, Value::Null));
        let kind = EventKind::ToolFinished {
            call: call(name, json!({"path": "a.ts"})),
            result,
        };
        let event = Box::new(Event::new("s_child", kind));
        session_evidence(&EventKind::SubagentEvent {
            id: "sa_1".to_owned(),
            event,
        })
    };
    assert_eq!(
        from_child("write"),
        Some(Seen::Edited {
            paths: vec!["a.ts".to_owned()]
        })
    );
    assert_eq!(from_child("read"), None);
}

#[test]
fn the_reason_of_a_turn_says_whether_work_goes_on() {
    let ended = |reason: &str| {
        session_evidence(&EventKind::TurnFinished {
            turn: 1,
            reason: reason.to_owned(),
        })
    };
    assert_eq!(ended("tool_use"), Some(Seen::Round));
    let looping = Seen::Attention {
        kind: TaskAttentionKind::Looping,
        until: None,
    };
    assert_eq!(ended("repetition_loop"), Some(looping));
    let repairing = Seen::Reopened {
        reason: TaskAttentionKind::Repairing,
    };
    assert_eq!(ended("critic_repair"), Some(repairing));
    assert_eq!(ended("end"), None);
}
