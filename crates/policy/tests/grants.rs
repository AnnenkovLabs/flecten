//! What an answer of the user allows from then on.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fl_events::approval::{
    ApprovalChoice, GrantScope, PermissionAction as Action, PermissionPolicy as Policy,
    PermissionRequest,
};
use fl_policy::{RuleEngine, RuleEngineOptions, grant_label, permission_request_key};
use fl_ports::PermissionEngine;
use serde_json::json;

use crate::support::{args, ask, child, echo, engine, options, policy, remember, risk, rule};

fn command(value: serde_json::Value) -> PermissionRequest {
    PermissionRequest {
        args: args(value),
        ..echo()
    }
}

fn in_session(session: Option<&str>) -> PermissionRequest {
    PermissionRequest {
        session_id: session.map(str::to_owned),
        ..echo()
    }
}

#[test]
fn a_lasting_grant_binds_command_folder_actor_and_risks() {
    let engine = engine(vec![rule(Action::Shell, Policy::Ask)]);
    engine.approve(&ask(&engine, &echo()), ApprovalChoice::AllowAlways, None);
    let allowed = engine.check(&echo());
    assert_eq!(allowed.policy, Policy::Allow);
    let reason = "bash (shell): allowed by rule. Note: Exact operation approved by the user.";
    assert_eq!(allowed.reason, reason);
    for changed in [
        command(json!({ "command": "echo goodbye" })),
        command(json!({ "command": "echo hello", "background": true })),
        PermissionRequest {
            cwd: "/other".into(),
            ..echo()
        },
        PermissionRequest {
            actor: Some("another-agent".into()),
            ..echo()
        },
        PermissionRequest {
            risks: vec![risk("force-push")],
            ..echo()
        },
    ] {
        assert_eq!(policy(&engine, &changed), Policy::Ask);
    }
}

#[test]
fn a_connector_grant_allows_neither_other_arguments_nor_another_tool() {
    let engine = engine(Vec::new());
    let call = |tool: &str, to: &str| PermissionRequest {
        args: args(json!({ "recipient": to, "body": "hello" })),
        ..PermissionRequest::new(Action::Mcp, tool, "/workspace")
    };
    let send = call("mcp_server_send", "a");
    engine.approve(&ask(&engine, &send), ApprovalChoice::AllowAlways, None);
    assert_eq!(policy(&engine, &send), Policy::Allow);
    assert_eq!(policy(&engine, &call("mcp_server_send", "b")), Policy::Ask);
    assert_eq!(
        policy(&engine, &call("mcp_server_delete", "a")),
        Policy::Ask
    );
}

#[test]
fn a_session_grant_reaches_neither_another_chat_nor_the_settings() {
    let (remember, saved) = remember();
    let engine = RuleEngine::new(options(Vec::new()), None, Some(remember));
    engine.approve(&ask(&engine, &echo()), ApprovalChoice::AllowSession, None);
    assert_eq!(policy(&engine, &echo()), Policy::Allow);
    assert_eq!(policy(&engine, &in_session(Some("chat-b"))), Policy::Ask);
    assert_eq!(policy(&engine, &in_session(None)), Policy::Ask);
    assert!(saved.lock().unwrap().is_empty());
}

#[test]
fn new_rules_take_back_session_grants_and_waiting_allows() {
    let engine = engine(Vec::new());
    engine.approve(&ask(&engine, &echo()), ApprovalChoice::AllowSession, None);
    let id = ask(&engine, &command(json!({ "command": "echo later" })));
    engine.replace_rules(options(vec![rule(Action::Shell, Policy::Deny)]));
    assert_eq!(policy(&engine, &echo()), Policy::Deny);
    let answer = engine
        .approve(&id, ApprovalChoice::AllowOnce, None)
        .unwrap();
    assert_eq!(answer.choice, ApprovalChoice::Deny);
}

#[test]
fn the_same_settings_keep_the_grants() {
    let same = || RuleEngineOptions {
        grant_epoch: Some("one".into()),
        ..options(vec![rule(Action::Shell, Policy::Ask)])
    };
    let engine = RuleEngine::new(same(), None, None);
    engine.approve(&ask(&engine, &echo()), ApprovalChoice::AllowSession, None);
    let revision = engine.revision();
    engine.replace_rules(same());
    assert_eq!(
        (policy(&engine, &echo()), engine.revision()),
        (Policy::Allow, revision)
    );
    engine.replace_rules(RuleEngineOptions {
        grant_epoch: Some("two".into()),
        ..same()
    });
    assert_eq!(policy(&engine, &echo()), Policy::Ask);
}

#[test]
fn the_key_ignores_the_order_of_arguments_and_paths() {
    let key = |value| permission_request_key(&command(value));
    let one = key(json!({ "a": 1, "b": { "x": 2, "y": 3 } }));
    assert_eq!(one, key(json!({ "b": { "y": 3, "x": 2 }, "a": 1 })));
    assert_ne!(one, key(json!({ "b": { "y": 3, "x": 2 }, "a": 2 })));
    let with = |paths: &[&str]| {
        let paths = paths.iter().map(|path| (*path).to_owned()).collect();
        permission_request_key(&PermissionRequest { paths, ..echo() })
    };
    assert_eq!(with(&["b", "a"]), with(&["/workspace/a", "b", "./b"]));
    assert_ne!(with(&["b", "a"]), with(&["b"]));
    // The bytes older versions hashed, so that their saved grants stay good.
    let canonical = concat!(
        r#"{"action":"shell","actor":"","arguments":{"command":"echo hello"},"cwd":"/workspace","#,
        r#""humanOnly":false,"paths":[],"risks":[],"target":"echo hello","tool":"bash"}"#
    );
    if cfg!(unix) {
        let expected = fl_base::hash::sha256_hex(canonical.as_bytes());
        assert_eq!(permission_request_key(&echo()), expected);
    }
    assert_eq!(grant_label(&echo()), "bash: echo hello\n/workspace");
}

#[test]
fn a_grant_of_a_child_counts_above_it_within_the_denies_of_the_parent() {
    let parent = engine(vec![rule(Action::Shell, Policy::Ask)]);
    let child = child(vec![rule(Action::Shell, Policy::Allow)], &parent);
    let told = Arc::new(AtomicUsize::new(0));
    let count = told.clone();
    let subscription = child.subscribe(Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    }));
    let operation = PermissionRequest {
        actor: Some("researcher".into()),
        ..echo()
    };
    let asked = child.decide(&operation);
    assert_eq!(
        asked.reason,
        "Parent permission: bash (shell): approval required."
    );
    assert!(parent.pending().is_empty());
    child.approve(
        &asked.approval_id.unwrap(),
        ApprovalChoice::AllowSession,
        None,
    );
    assert!(told.load(Ordering::Relaxed) > 0);
    assert_eq!(policy(&child, &operation), Policy::Allow);
    assert_eq!(policy(&parent, &operation), Policy::Allow);
    let elsewhere = PermissionRequest {
        session_id: Some("other".into()),
        ..operation.clone()
    };
    assert_eq!(policy(&parent, &elsewhere), Policy::Ask);

    let before = told.load(Ordering::Relaxed);
    let revision = child.revision();
    parent.replace_rules(options(vec![rule(Action::Shell, Policy::Deny)]));
    assert_eq!(told.load(Ordering::Relaxed), before + 1);
    assert_ne!(child.revision(), revision);
    assert_eq!(policy(&child, &operation), Policy::Deny);
    drop(subscription);
    parent.replace_rules(options(Vec::new()));
    assert_eq!(told.load(Ordering::Relaxed), before + 1);
}

#[test]
fn a_journaled_grant_comes_back_only_in_its_chat_under_the_same_settings() {
    let settings = |epoch: &str| RuleEngineOptions {
        grant_epoch: Some(epoch.into()),
        ..options(vec![rule(Action::Shell, Policy::Ask)])
    };
    let engine = RuleEngine::new(settings("one"), None, None);
    assert_eq!(engine.session_grant(&echo()), None);
    engine.approve(&ask(&engine, &echo()), ApprovalChoice::AllowSession, None);
    let grant = engine.session_grant(&echo()).unwrap();
    assert!(matches!(grant.scope, GrantScope::Exact { .. }));

    let restarted = RuleEngine::new(settings("one"), None, None);
    assert!(!restarted.restore_session_grant(&grant, "chat-b"));
    assert_eq!(policy(&restarted, &echo()), Policy::Ask);
    let below = child(vec![rule(Action::Shell, Policy::Allow)], &restarted);
    assert!(below.restore_session_grant(&grant, "chat-a"));
    assert_eq!(policy(&restarted, &echo()), Policy::Allow);
    // The settings were changed and changed back in between.
    let changed = RuleEngine::new(settings("two"), None, None);
    assert!(!changed.restore_session_grant(&grant, "chat-a"));
}
