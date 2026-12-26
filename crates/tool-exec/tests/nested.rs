//! Calls that a tool makes itself.

use fl_events::approval::{ApprovalChoice, PermissionAction as Action, PermissionPolicy as Policy};
use fl_events::hooks::HookName;
use fl_events::{EventKind, ToolResult};
use fl_ports::testing::FakeTool;
use serde_json::json;

use crate::support::{Chat, error, hooks, mutating, ok, recording, rule, tool};

/// Calls the tool of its arguments and gives its result back.
fn program() -> FakeTool {
    tool("batch_exec", |args, context| async move {
        let tools = context.tools.clone().unwrap();
        let name = args["tool"].as_str().unwrap();
        let Some(tool) = tools.resolve(name) else {
            return ToolResult {
                error: Some(format!("no {name}")),
                ..ToolResult::default()
            };
        };
        tools.invoke(tool, args["args"].clone(), context).await
    })
}

#[tokio::test]
async fn a_call_inside_a_call_passes_the_same_checks() {
    let (bash, ran) = recording("bash");
    let mut chat = Chat::new(vec![program(), mutating(bash)]);
    let engine = chat.rules(vec![rule(Action::Shell, Policy::Ask)]);
    let user = chat.user(&engine, |prompt| {
        let id = prompt.call_id.as_deref().unwrap();
        if id == "call_1" {
            return ApprovalChoice::AllowOnce;
        }
        assert!(id.starts_with("call_1-"));
        ApprovalChoice::Deny
    });
    let runner = hooks(&[HookName::PreToolUse], |_, _| None);
    chat.execution.hooks = Some(runner.clone());
    let args = json!({ "tool": "Bash", "args": { "command": "ls" } });
    let result = chat.one("batch_exec", args).await;
    assert!(error(&result).starts_with("User denied this tool call."));
    assert_eq!((user.questions(), ran.lock().unwrap().len()), (2, 0));
    assert_eq!(runner.seen.lock().unwrap().len(), 2);
    // Only the outer call is a call of the model.
    let events = chat.events.lock().unwrap();
    let started = events
        .iter()
        .filter(|event| matches!(event, EventKind::ToolStarted { .. }));
    assert_eq!(started.count(), 1);
}

#[tokio::test]
async fn output_of_a_call_inside_belongs_to_the_outer_one() {
    let loud = tool("bash", |_, context| async move {
        context.progress.unwrap().output("building\n");
        ok("done")
    });
    let chat = Chat::new(vec![program(), mutating(loud)]);
    let args = json!({ "tool": "bash", "args": {} });
    assert_eq!(chat.one("batch_exec", args).await.output, "done");
    assert_eq!(
        chat.shown(),
        [("call_1".to_owned(), "building\n".to_owned())]
    );
    let result = chat.one("batch_exec", json!({ "tool": "missing" })).await;
    assert_eq!(error(&result), "no missing");
}
