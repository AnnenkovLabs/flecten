//! A chat without a model: its tools, its events and a user who answers.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fl_base::testing::{TempDir, temp_dir};
use fl_base::{Abort, BoxFuture, Result};
use fl_events::approval::{
    ApprovalChoice, ApprovalOutcome, ApprovalPrompt, ApprovalResolver, PermissionAction,
    PermissionPolicy, PermissionRule,
};
use fl_events::hooks::{HookInput, HookName, HookOutcome, HookRun};
use fl_events::{EventKind, ToolCall, ToolResult};
use fl_policy::{RuleEngine, RuleEngineOptions, WorkspacePolicy, WorkspacePolicyOptions};
use fl_ports::testing::{FakeTool, tool_context};
use fl_ports::{ApprovalGate, HookRunner, Mailbox, PermissionEngine, ToolContext};
use fl_tool_exec::{FinishedCall, ToolExecution, execute_calls};
use serde_json::Value;
use tokio::sync::Notify;

use crate::registry::Registry;

pub fn ok(output: impl Into<String>) -> ToolResult {
    ToolResult::ok(output.into())
}

/// A tool whose answer depends on its arguments and context.
pub fn tool<F, Out>(name: &str, answer: F) -> FakeTool
where
    F: Fn(Value, ToolContext) -> Out + Send + Sync + 'static,
    Out: Future<Output = ToolResult> + Send + 'static,
{
    FakeTool {
        answer: Arc::new(move |args, context| {
            let run = answer(args, context);
            Box::pin(async move { Ok(run.await) })
        }),
        ..FakeTool::new(name, "")
    }
}

pub fn mutating(mut tool: FakeTool) -> FakeTool {
    tool.spec.mutating = true;
    tool
}

/// Keeps the arguments a tool got and answers `ran`.
pub fn recording(name: &str) -> (FakeTool, Arc<Mutex<Vec<Value>>>) {
    let seen = Arc::<Mutex<Vec<Value>>>::default();
    let log = seen.clone();
    let tool = tool(name, move |args, _| {
        log.lock().unwrap().push(args);
        async { ok("ran") }
    });
    (tool, seen)
}

/// What the user presses for a question. Runs before the answer counts.
type Answer = Arc<dyn Fn(&ApprovalPrompt) -> ApprovalChoice + Send + Sync>;

/// A user who answers every question the same way, or only when told to.
pub struct User {
    engine: Arc<RuleEngine>,
    answer: Answer,
    feedback: Option<String>,
    pub asked: Mutex<Vec<ApprovalPrompt>>,
    /// Told after each question. With `waits`, the answer waits for `answers`.
    pub question: Notify,
    pub answers: Option<Arc<Notify>>,
}

impl User {
    fn new(engine: &Arc<RuleEngine>, answer: Answer) -> Self {
        Self {
            engine: engine.clone(),
            answer,
            feedback: None,
            asked: Mutex::default(),
            question: Notify::new(),
            answers: None,
        }
    }

    /// A user who writes something with every answer.
    pub fn saying(engine: &Arc<RuleEngine>, choice: ApprovalChoice, words: &str) -> Self {
        Self {
            feedback: Some(words.to_owned()),
            ..Self::new(engine, Arc::new(move |_| choice))
        }
    }

    /// How many questions there were.
    pub fn questions(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

/// The gate as the executor holds it.
struct Gate(Arc<User>);

impl ApprovalGate for Gate {
    fn wait(
        &self,
        prompt: ApprovalPrompt,
        signal: Abort,
        _authority: Option<Arc<dyn PermissionEngine>>,
    ) -> BoxFuture<'static, Result<ApprovalOutcome>> {
        let user = self.0.clone();
        user.asked.lock().unwrap().push(prompt.clone());
        user.question.notify_one();
        Box::pin(async move {
            if let Some(answers) = &user.answers {
                tokio::select! {
                    () = answers.notified() => {}
                    _ = signal.cancelled() => {
                        user.engine.cancel(&prompt.id);
                        return Ok(outcome(ApprovalChoice::Deny, ApprovalResolver::Aborted));
                    }
                }
            }
            let choice = (user.answer)(&prompt);
            let feedback = user.feedback.as_deref();
            let decision = user.engine.approve(&prompt.id, choice, feedback);
            if decision.is_none() {
                return Ok(outcome(ApprovalChoice::Deny, ApprovalResolver::Policy));
            }
            Ok(ApprovalOutcome {
                feedback: user.feedback.clone(),
                ..outcome(choice, ApprovalResolver::User)
            })
        })
    }
}

fn outcome(choice: ApprovalChoice, by: ApprovalResolver) -> ApprovalOutcome {
    ApprovalOutcome {
        choice,
        by,
        feedback: None,
    }
}

/// The hooks that a test gives an answer.
type HookAnswer = Arc<dyn Fn(HookName, &HookInput) -> Option<HookOutcome> + Send + Sync>;

pub struct Hooks {
    pub events: Vec<HookName>,
    pub answer: HookAnswer,
    pub seen: Mutex<Vec<(HookName, Value)>>,
}

impl HookRunner for Hooks {
    fn has(&self, event: HookName) -> bool {
        self.events.contains(&event)
    }

    fn run(
        &self,
        event: HookName,
        input: HookInput,
        _signal: Abort,
    ) -> BoxFuture<'static, HookOutcome> {
        if !self.events.contains(&event) {
            return Box::pin(async { HookOutcome::default() });
        }
        let shown = serde_json::to_value(&input).unwrap();
        self.seen.lock().unwrap().push((event, shown));
        let outcome = (self.answer)(event, &input).unwrap_or_default();
        Box::pin(async move { outcome })
    }
}

pub fn hooks(
    events: &[HookName],
    answer: impl Fn(HookName, &HookInput) -> Option<HookOutcome> + Send + Sync + 'static,
) -> Arc<Hooks> {
    Arc::new(Hooks {
        events: events.to_vec(),
        answer: Arc::new(answer),
        seen: Mutex::default(),
    })
}

/// A chat in a project folder `project` of a temporary folder.
pub struct Chat {
    pub dir: TempDir,
    pub root: PathBuf,
    pub events: Arc<Mutex<Vec<EventKind>>>,
    pub execution: ToolExecution,
}

impl Chat {
    pub fn new(tools: Vec<FakeTool>) -> Self {
        Self::with(Arc::new(Registry::new(tools)))
    }

    pub fn with(registry: Arc<Registry>) -> Self {
        let dir = temp_dir();
        let root = dir.join("project");
        std::fs::create_dir(&root).unwrap();
        let events = Arc::<Mutex<Vec<EventKind>>>::default();
        let log = events.clone();
        let execution = ToolExecution::new(
            registry,
            tool_context(&root),
            Arc::new(|tools, _, authorize| Arc::new(Registry::of(tools, Some(authorize)))),
            Arc::new(move |event| log.lock().unwrap().push(event)),
        );
        Self {
            dir,
            root,
            events,
            execution,
        }
    }

    /// Puts rules in force; the engine can change them later.
    pub fn rules(&mut self, rules: Vec<PermissionRule>) -> Arc<RuleEngine> {
        let engine = Arc::new(RuleEngine::new(options(rules), None, None));
        self.execution.context.permissions = Some(engine.clone());
        engine
    }

    /// A user who answers at once. Call it after `rules`.
    pub fn user(
        &mut self,
        engine: &Arc<RuleEngine>,
        answer: impl Fn(&ApprovalPrompt) -> ApprovalChoice + Send + Sync + 'static,
    ) -> Arc<User> {
        self.ask(User::new(engine, Arc::new(answer)))
    }

    /// A user who allows once, when `answers` of the result is told.
    pub fn slow_user(&mut self, engine: &Arc<RuleEngine>) -> Arc<User> {
        self.ask(User {
            answers: Some(Arc::new(Notify::new())),
            ..User::new(engine, Arc::new(|_| ApprovalChoice::AllowOnce))
        })
    }

    pub fn ask(&mut self, user: User) -> Arc<User> {
        let user = Arc::new(user);
        self.execution.context.approvals = Some(Arc::new(Gate(user.clone())));
        user
    }

    pub fn sandbox(&mut self) {
        let policy = WorkspacePolicy::new(WorkspacePolicyOptions {
            workspace_root: self.root.clone(),
            ..WorkspacePolicyOptions::default()
        });
        self.execution.context.boundary.sandbox = Some(Arc::new(policy));
    }

    /// Runs calls with the ids `call_1`, `call_2` and so on.
    pub async fn run(&self, calls: &[(&str, Value)]) -> Vec<FinishedCall> {
        let batch = execute_calls(numbered(calls), self.execution.clone()).await;
        assert!(batch.failure.is_none());
        batch.results
    }

    pub async fn one(&self, tool: &str, args: Value) -> ToolResult {
        self.run(&[(tool, args)]).await.remove(0).result
    }

    /// The same as `run`, beside the test.
    pub fn start(&self, calls: &[(&str, Value)]) -> tokio::task::JoinHandle<Vec<FinishedCall>> {
        let batch = execute_calls(numbered(calls), self.execution.clone());
        tokio::spawn(async move { batch.await.results })
    }

    /// The ids of the finished calls, in the order they finished.
    pub fn finished(&self) -> Vec<String> {
        let events = self.events.lock().unwrap();
        let calls = events.iter().filter_map(|event| match event {
            EventKind::ToolFinished { call, .. } => Some(call.id.clone()),
            _ => None,
        });
        calls.collect()
    }

    /// The outputs shown while calls ran, with the id of the call.
    pub fn shown(&self) -> Vec<(String, String)> {
        let events = self.events.lock().unwrap();
        let outputs = events.iter().filter_map(|event| match event {
            EventKind::ToolOutput { call_id, text, .. } => Some((call_id.clone(), text.clone())),
            _ => None,
        });
        outputs.collect()
    }
}

pub fn numbered(calls: &[(&str, Value)]) -> Vec<ToolCall> {
    let calls = calls.iter().enumerate();
    calls
        .map(|(index, (name, args))| ToolCall {
            id: format!("call_{}", index + 1),
            name: (*name).to_owned(),
            args: args.clone(),
            extra_content: None,
        })
        .collect()
}

pub fn options(rules: Vec<PermissionRule>) -> RuleEngineOptions {
    RuleEngineOptions {
        rules,
        ..RuleEngineOptions::default()
    }
}

pub fn rule(action: PermissionAction, policy: PermissionPolicy) -> PermissionRule {
    PermissionRule::new(action, policy)
}

pub fn error(result: &ToolResult) -> &str {
    result.error.as_deref().unwrap_or_default()
}

pub fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// An inbox that does something every time a call passes it.
struct Inbox<F>(F);

impl<F: Fn() + Send + Sync> Mailbox for Inbox<F> {
    fn pending(&self) -> bool {
        false
    }

    fn paused(&self) -> bool {
        false
    }

    fn peers_allowed(&self) -> bool {
        false
    }

    fn checkpoint(&self, _signal: Abort) -> BoxFuture<'_, Result<()>> {
        (self.0)();
        Box::pin(async { Ok(()) })
    }

    fn notices(&self) -> String {
        String::new()
    }

    fn close_if_empty(&self) -> bool {
        true
    }
}

/// Runs `pass` between the permission of a call and the last checks before it runs.
pub fn inbox(pass: impl Fn() + Send + Sync + 'static) -> Arc<dyn Mailbox> {
    Arc::new(Inbox(pass))
}

/// A hook that ran without an error.
pub fn hook_run() -> HookRun {
    serde_json::from_value(serde_json::json!({
        "event": "postToolUse", "index": 0, "ok": true, "durationMs": 1,
    }))
    .unwrap()
}
