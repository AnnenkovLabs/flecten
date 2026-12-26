//! Calls behind a protected provider: the model and the hooks see tags, the tools see secrets.

use std::sync::Arc;

use fl_events::approval::{ApprovalChoice, PermissionAction as Action, PermissionPolicy as Policy};
use fl_events::hooks::{HookName, HookOutcome};
use fl_policy::Protection;
use fl_ports::testing::FakeTool;
use fl_ports::{ProviderProtection, ToolSource};
use serde_json::{Value, json};

use crate::support::{Chat, error, hooks, mutating, ok, recording, rule, tool};

const SECRET: &str = "opaque-value-4711";

/// The protection and the tag of the secret it knows.
fn protection() -> (Arc<dyn ProviderProtection>, String) {
    let protection = Protection::new(&json!({ "apiKey": SECRET }));
    let tag = protection.vault().protect_text(SECRET);
    assert!(tag.starts_with("[[secret_"));
    (Arc::new(protection), tag)
}

#[tokio::test]
async fn an_edit_gets_the_secret_and_nobody_else_does() {
    let (edit, ran) = recording("edit");
    let read = tool("read", |_, _| async { ok(format!("TOKEN={SECRET}")) });
    let mut chat = Chat::new(vec![read, mutating(edit)]);
    let (protection, tag) = protection();
    chat.execution.context.provider_protection = Some(protection);
    let engine = chat.rules(vec![
        rule(Action::Read, Policy::Allow),
        rule(Action::Write, Policy::Allow),
    ]);
    let user = chat.user(&engine, |prompt| {
        assert!(prompt.human_only);
        ApprovalChoice::AllowOnce
    });
    let runner = hooks(
        &[
            HookName::PreToolUse,
            HookName::PostToolUse,
            HookName::ToolBatch,
        ],
        |_, _| None,
    );
    chat.execution.hooks = Some(runner.clone());

    let read = chat.one("read", json!({ "path": "a.env" })).await;
    assert_eq!(read.output, format!("TOKEN={tag}"));
    let edit = json!({ "path": "a.env", "edits": [{ "oldText": "x", "newText": tag }] });
    assert!(chat.one("edit", edit).await.ok);
    assert_eq!(user.questions(), 1);
    assert_eq!(ran.lock().unwrap()[0]["edits"][0]["newText"], SECRET);

    let hooks = {
        let seen = runner.seen.lock().unwrap();
        let inputs: Vec<&Value> = seen.iter().map(|(_, input)| input).collect();
        serde_json::to_string(&inputs).unwrap()
    };
    let events = format!("{:?}", chat.events.lock().unwrap());
    assert!(hooks.contains(&tag) && events.contains(&tag));
    assert!(!hooks.contains(SECRET) && !events.contains(SECRET));

    let forged = tag.replace(&tag[9..13], "ffff");
    let forged = chat
        .one("edit", json!({ "path": "a.env", "newText": forged }))
        .await;
    assert_eq!(forged.data.unwrap()["kind"], "permission");
    assert_eq!((user.questions(), ran.lock().unwrap().len()), (1, 1));
}

#[tokio::test]
async fn arguments_of_a_hook_get_their_secrets_back() {
    let (write, ran) = recording("write");
    let mut chat = Chat::new(vec![mutating(write)]);
    let (protection, tag) = protection();
    chat.execution.context.provider_protection = Some(protection);
    let engine = chat.rules(vec![rule(Action::Write, Policy::Allow)]);
    chat.user(&engine, |_| ApprovalChoice::AllowOnce);
    chat.execution.hooks = Some(hooks(&[HookName::PreToolUse], |_, input| {
        let mut args = input.tool_args.clone()?.as_object()?.clone();
        args.insert("path".into(), "b.txt".into());
        Some(HookOutcome {
            updated_input: Some(args),
            ..HookOutcome::default()
        })
    }));
    let result = chat
        .one("write", json!({ "path": "a.txt", "content": tag }))
        .await;
    assert!(result.ok, "{result:?}");
    assert_eq!(
        *ran.lock().unwrap(),
        [json!({ "path": "b.txt", "content": SECRET })]
    );
}

#[tokio::test]
async fn live_output_never_shows_a_secret_split_in_two() {
    let bash = tool("bash", |_, context| async move {
        let progress = context.progress.unwrap();
        let (start, end) = SECRET.split_at(6);
        progress.output(&format!("key {start}"));
        progress.output(end);
        ok("done")
    });
    let mut chat = Chat::new(vec![bash]);
    let (protection, tag) = protection();
    chat.execution.context.provider_protection = Some(protection);
    let engine = chat.rules(vec![rule(Action::Shell, Policy::Allow)]);
    chat.user(&engine, |_| ApprovalChoice::AllowOnce);
    chat.one("bash", json!({ "command": "env" })).await;
    let shown: String = chat.shown().into_iter().map(|(_, text)| text).collect();
    assert!(shown.contains(&tag) && !shown.contains(SECRET), "{shown}");
}

#[tokio::test]
async fn delegation_and_modules_need_a_human() {
    let mut module = FakeTool::new("deploy", "deployed");
    module.spec.source = ToolSource::Module;
    let mut chat = Chat::new(vec![FakeTool::new("task", "report"), module]);
    let (protection, _) = protection();
    chat.execution.context.provider_protection = Some(protection);
    let result = chat.one("task", json!({ "prompt": "Look" })).await;
    assert_eq!(
        error(&result),
        "Provider protection requires a human approval channel"
    );
    chat.rules(vec![rule(Action::Skill, Policy::Allow)]);
    for name in ["task", "deploy"] {
        let result = chat.one(name, json!({ "prompt": "Look" })).await;
        assert_eq!(result.data.unwrap()["kind"], "approval");
    }
}
