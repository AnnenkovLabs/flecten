//! Short ways to write rules and requests.

use std::sync::{Arc, Mutex};

use fl_base::json::JsonObject;
use fl_events::approval::{
    PermissionAction as Action, PermissionPolicy as Policy, PermissionRequest, PermissionRisk,
    PermissionRule, ToolSafety,
};
use fl_policy::{Remember, RuleEngine, RuleEngineOptions};
use fl_ports::PermissionEngine;
use serde_json::Value;

pub fn rule(action: Action, policy: Policy) -> PermissionRule {
    PermissionRule::new(action, policy)
}

pub fn below(path: &str, rule: PermissionRule) -> PermissionRule {
    PermissionRule {
        path_prefix: Some(path.into()),
        ..rule
    }
}

pub fn checkpoint(action: Action) -> PermissionRule {
    PermissionRule {
        checkpoint: Some(true),
        ..rule(action, Policy::Ask)
    }
}

pub fn options(rules: Vec<PermissionRule>) -> RuleEngineOptions {
    RuleEngineOptions {
        rules,
        ..RuleEngineOptions::default()
    }
}

pub fn engine(rules: Vec<PermissionRule>) -> RuleEngine {
    RuleEngine::new(options(rules), None, None)
}

pub fn child(rules: Vec<PermissionRule>, parent: &RuleEngine) -> RuleEngine {
    RuleEngine::new(options(rules), Some(Arc::new(parent.clone())), None)
}

pub fn args(value: Value) -> Option<JsonObject> {
    value.as_object().cloned()
}

/// `echo hello` in chat-a.
pub fn echo() -> PermissionRequest {
    PermissionRequest {
        session_id: Some("chat-a".into()),
        target: Some("echo hello".into()),
        args: args(serde_json::json!({ "command": "echo hello" })),
        safety: Some(ToolSafety::Unbounded),
        ..PermissionRequest::new(Action::Shell, "bash", "/workspace")
    }
}

pub fn risk(id: &str) -> PermissionRisk {
    PermissionRisk {
        id: id.into(),
        label: "Destroy".into(),
        detail: "No undo".into(),
    }
}

/// The policy an engine gives a request.
pub fn policy(engine: &RuleEngine, request: &PermissionRequest) -> Policy {
    engine.check(request).policy
}

/// Asks and gives the id of the waiting request.
pub fn ask(engine: &RuleEngine, request: &PermissionRequest) -> String {
    engine
        .decide(request)
        .approval_id
        .expect("the request waits")
}

/// Every set of rules that was saved.
pub type Saved = Arc<Mutex<Vec<Vec<PermissionRule>>>>;

/// Settings that take every rule at once.
pub fn remember() -> (Remember, Saved) {
    let saved = Saved::default();
    let store = saved.clone();
    let remember: Remember = Arc::new(move |rules, _| {
        store.lock().unwrap().push(rules);
        Box::pin(async { Ok(()) })
    });
    (remember, saved)
}
