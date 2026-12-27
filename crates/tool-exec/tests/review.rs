//! The automatic review of an operation without a rule.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::{Abort, Error};
use fl_events::EventKind;
use fl_events::approval::{
    ApprovalChoice, PermissionAction as Action, PermissionPolicy as Policy, PermissionRule,
};
use fl_events::hooks::{HookName, HookOutcome};
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_policy::RuleEngine;
use fl_ports::testing::{ScriptedProvider, Turn, text_turn, tool_turn};
use fl_ports::{ModelProvider, ModelStream, OnRateLimit, OsSandbox};
use futures_util::stream::{self, StreamExt};
use serde_json::{Value, json};

use crate::support::{Chat, User, error, hooks, inbox, mutating, options, recording, rule};

const TEST: &str = "bun test";

struct Fixture {
    chat: Chat,
    engine: Arc<RuleEngine>,
    user: Arc<User>,
    ran: Arc<Mutex<Vec<Value>>>,
}

impl Fixture {
    /// A sandboxed `bash` whose rules leave commands to the review; the user denies everything.
    fn new(provider: Arc<dyn ModelProvider>) -> Self {
        let (bash, ran) = recording("bash");
        let mut chat = Chat::new(vec![mutating(bash)]);
        let engine = chat.rules(vec![rule(Action::Shell, Policy::Auto)]);
        let user = chat.user(&engine, |_| ApprovalChoice::Deny);
        chat.execution.context.boundary.os_sandbox = Some(Arc::new(OsSandbox {
            enabled: true,
            allow_network: false,
            workspace_root: chat.root.clone(),
            env_allowlist: Vec::new(),
            writable_paths: Vec::new(),
            read_only_paths: Vec::new(),
            read_denied_paths: Vec::new(),
            closed_paths: Vec::new(),
            temporary_directory: None,
            isolated: false,
        }));
        chat.execution.provider = Some(provider);
        chat.execution.user_source = Some("Run the tests".into());
        Self {
            chat,
            engine,
            user,
            ran,
        }
    }

    async fn command(&self, command: &str) -> fl_events::ToolResult {
        self.chat.one("bash", json!({ "command": command })).await
    }

    fn runs(&self) -> usize {
        self.ran.lock().unwrap().len()
    }
}

fn verdict(verdict: &str) -> Turn {
    let args = json!({ "verdict": verdict, "reason": "Safe: token-1234" });
    tool_turn(1, &[("permission_verdict", args)])
}

#[tokio::test]
async fn an_allowed_call_runs_once_and_grants_nothing() {
    let provider = ScriptedProvider::new(vec![verdict("allow"), verdict("ask")]);
    let mut fixture = Fixture::new(provider.clone());
    fixture.chat.execution.context.secrets = Arc::new(vec!["token-1234".into()]);
    let result = fixture.command(TEST).await;
    assert!(result.ok, "{result:?}");
    let review = &result.data.as_ref().unwrap()["permissionReview"];
    assert_eq!(
        (&review["verdict"], &review["status"], &review["reason"]),
        (
            &json!("allow"),
            &json!("reviewed"),
            &json!("Safe: [redacted]")
        )
    );
    assert_eq!(review["provider"], "scripted");
    assert_eq!(
        result.notice.as_deref(),
        Some("Automatic permission review approved this exact call.")
    );
    let requests = provider.requests();
    assert_eq!(
        (requests[0].messages.len(), requests[0].tools.len()),
        (1, 1)
    );
    let events = fixture.chat.events.lock().unwrap().clone();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, EventKind::Usage { .. }))
    );

    let again = fixture.command(TEST).await;
    assert_eq!(again.data.unwrap()["permissionReview"]["verdict"], "ask");
    assert_eq!(
        (
            provider.requests().len(),
            fixture.user.questions(),
            fixture.runs()
        ),
        (2, 1, 1)
    );
}

#[tokio::test]
async fn only_an_open_question_of_a_routine_command_is_reviewed() {
    let provider = ScriptedProvider::new(Vec::new());
    let fixture = Fixture::new(provider.clone());
    let checkpoint = PermissionRule {
        checkpoint: Some(true),
        ..rule(Action::Shell, Policy::Ask)
    };
    for rules in [
        vec![rule(Action::Shell, Policy::Ask)],
        vec![rule(Action::Shell, Policy::Deny)],
        vec![rule(Action::Shell, Policy::Auto), checkpoint],
    ] {
        fixture.engine.replace_rules(options(rules));
        assert!(!fixture.command(TEST).await.ok);
    }
    fixture
        .engine
        .replace_rules(options(vec![rule(Action::Shell, Policy::Auto)]));
    assert!(!fixture.command("git push --force").await.ok);
    assert_eq!((provider.requests().len(), fixture.runs()), (0, 0));
}

#[tokio::test]
async fn an_answer_that_is_no_verdict_leaves_the_question_to_the_user() {
    let two = json!({ "verdict": "allow", "reason": "ok" });
    let turns = [
        verdict("ask"),
        verdict("maybe"),
        text_turn("Allowed."),
        tool_turn(
            1,
            &[
                ("permission_verdict", two.clone()),
                ("permission_verdict", two.clone()),
            ],
        ),
        tool_turn(1, &[("bash", two)]),
        tool_turn(
            1,
            &[(
                "permission_verdict",
                json!({ "verdict": "allow", "reason": " " }),
            )],
        ),
        vec![Err(Error::internal("token-1234 leaked"))],
        Vec::new(),
    ];
    for turn in turns {
        let fixture = Fixture::new(ScriptedProvider::new(vec![turn]));
        let result = fixture.command(TEST).await;
        assert!(!result.ok);
        assert!(
            !result.data.unwrap()["permissionReview"]
                .to_string()
                .contains("leaked")
        );
        assert_eq!((fixture.user.questions(), fixture.runs()), (1, 0));
    }
}

/// Gives its answer after `before` ran, or never.
struct Slow {
    before: Option<Box<dyn Fn() + Send + Sync>>,
}

impl ModelProvider for Slow {
    fn id(&self) -> &str {
        "slow"
    }

    fn model(&self) -> &str {
        "slow-model"
    }

    fn stream(&self, _: ModelRequest, _: Abort, _: Option<OnRateLimit>) -> ModelStream {
        let Some(before) = &self.before else {
            return stream::pending::<fl_base::Result<ModelEvent>>().boxed();
        };
        before();
        stream::iter(verdict("allow")).boxed()
    }
}

#[tokio::test]
async fn a_provider_that_ignores_the_signal_times_out() {
    let mut fixture = Fixture::new(Arc::new(Slow { before: None }));
    fixture.chat.execution.permission_review_timeout = Some(Duration::from_millis(10));
    let result = fixture.command(TEST).await;
    assert_eq!(
        result.data.unwrap()["permissionReview"]["status"],
        "timeout"
    );
    assert_eq!((fixture.user.questions(), fixture.runs()), (1, 0));
}

#[tokio::test]
async fn cancelling_a_review_asks_nobody() {
    let signal = Abort::new();
    let stop = signal.clone();
    let mut fixture = Fixture::new(Arc::new(Slow {
        before: Some(Box::new(move || stop.cancel())),
    }));
    fixture.chat.execution.context.signal = signal;
    let result = fixture.command(TEST).await;
    assert_eq!(result.data.unwrap()["errorKind"], "aborted");
    assert_eq!((fixture.user.questions(), fixture.runs()), (0, 0));
}

#[tokio::test]
async fn new_rules_during_a_review_make_it_worthless() {
    let engine = Arc::<Mutex<Option<Arc<RuleEngine>>>>::default();
    let changed = engine.clone();
    let before = move || {
        let engine = changed.lock().unwrap().clone().unwrap();
        engine.replace_rules(options(vec![
            rule(Action::Shell, Policy::Auto),
            rule(Action::Read, Policy::Ask),
        ]));
    };
    let fixture = Fixture::new(Arc::new(Slow {
        before: Some(Box::new(before)),
    }));
    *engine.lock().unwrap() = Some(fixture.engine.clone());
    let result = fixture.command(TEST).await;
    assert_eq!(
        error(&result),
        "Permission settings changed during automatic review. Request permission again."
    );
    assert_eq!(fixture.runs(), 0);
}

#[tokio::test]
async fn an_allowed_call_needs_the_same_words_of_the_user_until_it_runs() {
    let words = Arc::new(Mutex::new(Some("Run the tests".to_owned())));
    let source = words.clone();
    // Taken back during the review.
    let revoke = {
        let words = words.clone();
        move || *words.lock().unwrap() = None
    };
    let mut fixture = Fixture::new(Arc::new(Slow {
        before: Some(Box::new(revoke.clone())),
    }));
    fixture.chat.execution.context.permission_intent =
        Some(Arc::new(move || source.lock().unwrap().clone()));
    let result = fixture.command(TEST).await;
    assert_eq!(result.data.unwrap()["permissionReview"]["status"], "stale");
    assert_eq!(fixture.runs(), 0);

    // Taken back right before the call would run.
    *words.lock().unwrap() = Some("Run the tests".to_owned());
    fixture.chat.execution.provider = Some(ScriptedProvider::new(vec![verdict("allow")]));
    fixture.chat.execution.context.child_inbox = Some(inbox(revoke));
    let result = fixture.command(TEST).await;
    assert_eq!(
        error(&result),
        "Human authorization changed before execution. Request permission again."
    );
    assert_eq!(fixture.runs(), 0);
}

#[tokio::test]
async fn without_human_words_or_a_sandbox_no_model_is_asked() {
    let provider = ScriptedProvider::new(Vec::new());
    let mut fixture = Fixture::new(provider.clone());
    fixture.chat.execution.user_source = None;
    let result = fixture.command(TEST).await;
    assert_eq!(
        result.data.unwrap()["permissionReview"]["status"],
        "unavailable"
    );

    fixture.chat.execution.user_source = Some("Run the tests".into());
    fixture.chat.execution.context.boundary.os_sandbox = None;
    let result = fixture.command(TEST).await;
    assert_eq!(
        result.data.unwrap()["permissionReview"]["status"],
        "unavailable"
    );
    assert_eq!(
        (provider.requests().len(), fixture.user.questions()),
        (0, 2)
    );
}

#[tokio::test]
async fn a_hook_that_blocks_comes_before_the_review() {
    let provider = ScriptedProvider::new(Vec::new());
    let mut fixture = Fixture::new(provider.clone());
    fixture.chat.execution.hooks = Some(hooks(&[HookName::Permission], |_, _| {
        Some(HookOutcome {
            blocked: true,
            ..HookOutcome::default()
        })
    }));
    let result = fixture.command(TEST).await;
    assert_eq!(error(&result), "Permission hook denied the call");
    assert_eq!(
        (provider.requests().len(), fixture.user.questions()),
        (0, 0)
    );
}
