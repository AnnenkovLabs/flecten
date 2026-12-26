//! Requests that wait for the user, and what else decides them.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::approval::{
    ApprovalChoice, ApprovalOutcome, ApprovalPrompt, ApprovalResolver, PermissionAction as Action,
    PermissionPolicy as Policy, PermissionRequest, PermissionRisk, PermissionRule, ToolSafety,
};
use fl_events::{Event, EventKind};
use fl_policy::{RuleEngine, RuleEngineOptions};
use fl_ports::PermissionEngine;
use fl_session::ApprovalWaiters;

use crate::support::lock;

pub fn rules(action: Action, policy: Policy) -> RuleEngineOptions {
    RuleEngineOptions {
        rules: vec![PermissionRule::new(action, policy)],
        ..RuleEngineOptions::default()
    }
}

pub struct Desk {
    pub engine: RuleEngine,
    pub waiters: ApprovalWaiters,
    pub events: Arc<Mutex<Vec<Event>>>,
}

impl Desk {
    pub fn new(engine: RuleEngine) -> Self {
        Self::with_time(engine, Duration::from_secs(5))
    }

    pub fn with_time(engine: RuleEngine, time: Duration) -> Self {
        let events = Arc::<Mutex<Vec<Event>>>::default();
        let (heard, current) = (events.clone(), engine.clone());
        let waiters = ApprovalWaiters::new(
            Arc::new(move |event| lock(&heard).push(event)),
            Arc::new(move || Some(Arc::new(current.clone()))),
            Arc::new(move || time),
        );
        Self {
            engine,
            waiters,
            events,
        }
    }

    /// Asks through an engine and lets the call wait in the chat of the request.
    pub fn ask(
        &self,
        engine: &RuleEngine,
        request: &PermissionRequest,
        signal: &Abort,
    ) -> (String, BoxFuture<'static, Result<ApprovalOutcome>>) {
        let id = engine
            .decide(request)
            .approval_id
            .expect("the request waits");
        let chat = request.session_id.clone().expect("a chat");
        let prompt = prompt(&id, request);
        let authority: Arc<dyn PermissionEngine> = Arc::new(engine.clone());
        let waiting = self
            .waiters
            .gate(&chat)
            .wait(prompt, signal.clone(), Some(authority));
        (id, waiting)
    }

    pub fn resolved(&self) -> usize {
        let events = lock(&self.events);
        let resolved = |event: &&Event| matches!(event.kind, EventKind::ApprovalResolved { .. });
        events.iter().filter(resolved).count()
    }
}

pub fn prompt(id: &str, request: &PermissionRequest) -> ApprovalPrompt {
    ApprovalPrompt {
        id: id.into(),
        call_id: None,
        request: request.clone(),
        reason: "test".into(),
        human_only: false,
    }
}

pub fn shell() -> PermissionRequest {
    PermissionRequest {
        session_id: Some("chat".into()),
        ..PermissionRequest::new(Action::Shell, "bash", "/work")
    }
}

pub fn folder(tool: &str, path: &str) -> PermissionRequest {
    PermissionRequest {
        session_id: Some("chat".into()),
        path: Some(path.into()),
        safety: Some(ToolSafety::Bounded),
        ..PermissionRequest::new(Action::ExternalPath, tool, "/work")
    }
}

pub fn force_push() -> PermissionRequest {
    let command = "git push --force origin main";
    PermissionRequest {
        args: serde_json::json!({ "command": command })
            .as_object()
            .cloned(),
        target: Some(command.into()),
        safety: Some(ToolSafety::Unbounded),
        risks: vec![PermissionRisk {
            id: "git-push-force".into(),
            label: "Force push".into(),
            detail: "No undo".into(),
        }],
        ..shell()
    }
}

pub fn decided(choice: ApprovalChoice, by: ApprovalResolver) -> ApprovalOutcome {
    ApprovalOutcome {
        choice,
        by,
        feedback: None,
    }
}

#[tokio::test]
async fn new_rules_decide_a_waiting_request() {
    let desk = Desk::new(RuleEngine::new(
        rules(Action::Shell, Policy::Ask),
        None,
        None,
    ));
    let (_, waiting) = desk.ask(&desk.engine, &shell(), &Abort::new());
    desk.engine
        .replace_rules(rules(Action::Shell, Policy::Allow));
    let expected = decided(ApprovalChoice::AllowOnce, ApprovalResolver::Policy);
    assert_eq!(waiting.await.unwrap(), expected);
    assert!(desk.waiters.pending().is_empty() && desk.engine.pending().is_empty());
    let events = lock(&desk.events);
    assert!(matches!(
        events.last().unwrap().kind,
        EventKind::ApprovalResolved {
            choice: ApprovalChoice::AllowOnce,
            by: ApprovalResolver::Policy,
            ..
        }
    ));
}

#[tokio::test]
async fn a_folder_for_the_chat_releases_other_calls_but_no_checkpoint() {
    let ask = rules(Action::ExternalPath, Policy::Ask);
    let desk = Desk::new(RuleEngine::new(ask, None, None));
    let signal = Abort::new();
    let read = folder("read", "/reference");
    let (first, first_waits) = desk.ask(&desk.engine, &read, &signal);
    let nested = folder("grep", "/reference/nested");
    let (_, second_waits) = desk.ask(&desk.engine, &nested, &signal);
    let answer = desk
        .waiters
        .respond(&first, ApprovalChoice::AllowSession, None);
    answer.await.unwrap();
    let first = first_waits.await.unwrap();
    let by_user = decided(ApprovalChoice::AllowSession, ApprovalResolver::User);
    assert_eq!(first, by_user);
    let by_policy = decided(ApprovalChoice::AllowOnce, ApprovalResolver::Policy);
    assert_eq!(second_waits.await.unwrap(), by_policy);

    let checkpoint = PermissionRule {
        checkpoint: Some(true),
        ..PermissionRule::new(Action::ExternalPath, Policy::Ask)
    };
    let with = |rules: Vec<PermissionRule>| RuleEngineOptions {
        rules,
        ..RuleEngineOptions::default()
    };
    desk.engine.replace_rules(with(vec![checkpoint.clone()]));
    let (_, third_waits) = desk.ask(&desk.engine, &read, &signal);
    let allow = PermissionRule::new(Action::ExternalPath, Policy::Allow);
    desk.engine.replace_rules(with(vec![allow, checkpoint]));
    let shown: Vec<_> = desk
        .waiters
        .pending()
        .iter()
        .map(|card| card.human_only)
        .collect();
    assert_eq!(shown, [Some(true)]);
    signal.cancel();
    let aborted = decided(ApprovalChoice::Deny, ApprovalResolver::Aborted);
    assert_eq!(third_waits.await.unwrap(), aborted);
}

#[tokio::test]
async fn a_grant_in_a_subagent_releases_its_parent_and_siblings() {
    let ask = || rules(Action::ExternalPath, Policy::Ask);
    let parent = RuleEngine::new(ask(), None, None);
    let below = || RuleEngine::new(ask(), Some(Arc::new(parent.clone())), None);
    let (child, sibling) = (below(), below());
    let desk = Desk::new(parent.clone());
    let reference = fl_base::testing::absolute("/reference");
    let read = folder("read", &reference);
    let signal = Abort::new();
    let (_, parent_waits) = desk.ask(&parent, &read, &signal);
    let (id, child_waits) = desk.ask(&child, &read, &signal);
    let (_, sibling_waits) = desk.ask(&sibling, &read, &signal);
    let answer = desk
        .waiters
        .respond(&id, ApprovalChoice::AllowSession, None);
    answer.await.unwrap();
    let by_policy = decided(ApprovalChoice::AllowOnce, ApprovalResolver::Policy);
    assert_eq!(parent_waits.await.unwrap(), by_policy);
    assert_eq!(child_waits.await.unwrap().by, ApprovalResolver::User);
    assert_eq!(sibling_waits.await.unwrap(), by_policy);
    assert_eq!(child.external_roots(Some("chat"), "/work"), [reference]);
    parent.replace_rules(ask());
    assert_eq!(child.check(&read).policy, Policy::Ask);
    assert!(child.external_roots(Some("chat"), "/work").is_empty());
}

#[tokio::test]
async fn an_unanswered_request_is_denied_and_no_later_rule_allows_it() {
    let engine = RuleEngine::new(rules(Action::Shell, Policy::Ask), None, None);
    let desk = Desk::with_time(engine, Duration::from_millis(20));
    let (id, waiting) = desk.ask(&desk.engine, &shell(), &Abort::new());
    // The deadline has passed, and the timer of the request has not run yet.
    std::thread::sleep(Duration::from_millis(30));
    desk.engine
        .replace_rules(rules(Action::Shell, Policy::Allow));
    let timeout = decided(ApprovalChoice::Deny, ApprovalResolver::Timeout);
    assert_eq!(waiting.await.unwrap(), timeout);
    assert!(desk.waiters.pending().is_empty() && desk.engine.pending().is_empty());
    let late = desk.waiters.respond(&id, ApprovalChoice::AllowOnce, None);
    assert!(late.await.unwrap().is_none());
}

#[tokio::test]
async fn a_gate_of_one_chat_refuses_the_request_of_another() {
    let desk = Desk::new(RuleEngine::new(
        rules(Action::Shell, Policy::Ask),
        None,
        None,
    ));
    let id = desk.engine.decide(&shell()).approval_id.unwrap();
    let waiting = desk
        .waiters
        .gate("another chat")
        .wait(prompt(&id, &shell()), Abort::new(), None);
    let denied = decided(ApprovalChoice::Deny, ApprovalResolver::Policy);
    assert_eq!(waiting.await.unwrap(), denied);
    let answer = desk
        .waiters
        .respond(&id, ApprovalChoice::AllowSession, None);
    assert!(answer.await.unwrap().is_none());
    assert!(desk.engine.pending().is_empty());
}
