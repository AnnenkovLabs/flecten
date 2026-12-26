use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{Abort, BoxFuture, Result};
use fl_events::approval::{ApprovalOutcome, ApprovalPrompt, PermissionAction, PermissionRequest};
use fl_events::{Message, ToolCall, ToolResult};
use fl_ports::testing::{tool_context, tool_limits};
use fl_ports::{
    ApprovalGate, PermissionEngine, Tool, ToolContext, ToolFailureKind, ToolLoading, ToolRegistry,
    ToolSpec, tool_failure,
};
use fl_tools_session::{Registry, RegistryOptions};
use serde_json::{Value, json};

type Answer =
    Arc<dyn Fn(ToolContext, usize) -> BoxFuture<'static, Result<ToolResult>> + Send + Sync>;

struct Fake {
    spec: ToolSpec,
    calls: AtomicUsize,
    budget: Option<Duration>,
    answer: Answer,
}

impl Tool for Fake {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn timeout(&self, _: &Value, _: &ToolContext) -> Option<Duration> {
        self.budget
    }

    fn execute(&self, _: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        (self.answer)(context, self.calls.fetch_add(1, Ordering::SeqCst))
    }
}

fn fake(name: &str, answer: Answer) -> Fake {
    let Value::Object(parameters) = json!({
        "type": "object",
        "properties": { "label": { "type": "string", "description": "The branch label." } },
    }) else {
        unreachable!()
    };
    Fake {
        spec: ToolSpec::new(name, "Secret description.", parameters),
        calls: AtomicUsize::new(0),
        budget: None,
        answer,
    }
}

pub fn says(text: &'static str) -> Answer {
    Arc::new(move |_, _| Box::pin(async move { Ok(ToolResult::ok(text.into())) }))
}

pub fn waiting(name: &str, group: &str) -> Arc<dyn Tool> {
    let mut tool = fake(name, says("done"));
    tool.spec.loading = Some(ToolLoading::Rare);
    tool.spec.group = Some(group.into());
    Arc::new(tool)
}

pub fn call(name: &str, args: Value) -> ToolCall {
    ToolCall {
        id: "1".into(),
        name: name.into(),
        args,
        extra_content: None,
    }
}

pub fn deferred(tools: Vec<Arc<dyn Tool>>) -> Arc<Registry> {
    let mut options = RegistryOptions::new(tool_limits());
    options.deferred = true;
    Registry::new(tools, options)
}

pub fn names(registry: &dyn ToolRegistry) -> Vec<String> {
    registry.specs().into_iter().map(|spec| spec.name).collect()
}

pub async fn run(registry: &dyn ToolRegistry, call: ToolCall, context: ToolContext) -> ToolResult {
    match registry.prepare(&call) {
        Ok(prepared) => registry.run(prepared, context).await,
        Err(refused) => *refused,
    }
}

#[tokio::test]
async fn waiting_tools_are_listed_and_loaded_on_demand() {
    let dir = fl_base::testing::temp_dir();
    let read = Arc::new(fake("read", says("x")));
    let registry = deferred(vec![read, waiting("worktree_create", "worktree")]);
    assert_eq!(names(registry.as_ref()), ["read", "tool_search"]);
    let search = registry.get("tool_search").expect("search");
    assert!(
        search
            .spec()
            .description
            .contains("- worktree: worktree_create")
    );
    assert!(!search.spec().description.contains("Secret description"));

    let refused = registry
        .prepare(&call("worktree_create", json!({})))
        .err()
        .expect("not loaded");
    assert!(
        refused
            .output
            .contains("- label (string, optional): The branch label.")
    );
    assert!(registry.loaded_tools().is_empty());
    registry.load_refused(&refused);
    assert!(
        registry
            .prepare(&call("worktree_create", json!({})))
            .is_ok()
    );

    let result = run(
        registry.as_ref(),
        call(
            "tool_search",
            json!({ "names": ["worktree_create", "worktree_creat"] }),
        ),
        tool_context(dir.as_ref()),
    )
    .await;
    assert!(result.ok);
    assert!(
        result
            .output
            .contains("worktree_create is already available")
    );
    assert!(result.output.contains("Closest: worktree_create."));
    assert_eq!(
        names(registry.as_ref()).last().map(String::as_str),
        Some("worktree_create")
    );

    let fresh = Arc::clone(&registry).for_session(&[] as &[Message]);
    assert!(fresh.loaded_tools().is_empty());
    let found = run(
        fresh.as_ref(),
        call("tool_search", json!({ "query": "worktrees" })),
        tool_context(dir.as_ref()),
    )
    .await;
    assert_eq!(
        found.data.expect("data")["loaded"],
        json!(["worktree_create"])
    );
}

#[tokio::test(start_paused = true)]
async fn only_safe_tools_retry_transient_failures() {
    let dir = fl_base::testing::temp_dir();
    let flaky: Answer = Arc::new(|_, attempt| {
        Box::pin(async move {
            if attempt == 0 {
                return Err(tool_failure(ToolFailureKind::Transient, "reset"));
            }
            Ok(ToolResult::ok("ok".into()))
        })
    });
    let mut writing = fake("write_it", Arc::clone(&flaky));
    writing.spec.mutating = true;
    let registry = Registry::new(
        vec![Arc::new(fake("look", flaky)), Arc::new(writing)],
        RegistryOptions::new(tool_limits()),
    );
    let looked = run(
        registry.as_ref(),
        call("look", json!({})),
        tool_context(dir.as_ref()),
    )
    .await;
    assert!(looked.ok);
    assert_eq!(looked.attempts, Some(2));
    assert!(looked.full_output_path.is_some());
    let wrote = run(
        registry.as_ref(),
        call("write_it", json!({})),
        tool_context(dir.as_ref()),
    )
    .await;
    assert!(!wrote.ok);
    assert_eq!(wrote.attempts, None);
}

struct SlowGate;

impl ApprovalGate for SlowGate {
    fn wait(
        &self,
        _: ApprovalPrompt,
        _: Abort,
        _: Option<Arc<dyn PermissionEngine>>,
    ) -> BoxFuture<'static, Result<ApprovalOutcome>> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_secs(100)).await;
            Err(fl_base::Error::cancelled())
        })
    }
}

#[tokio::test(start_paused = true)]
async fn waiting_for_the_person_does_not_count_against_the_timeout() {
    let dir = fl_base::testing::temp_dir();
    let asks: Answer = Arc::new(|context, _| {
        Box::pin(async move {
            let gate = context.approvals.clone().expect("gate");
            let prompt = ApprovalPrompt {
                id: "a".into(),
                request: PermissionRequest::new(PermissionAction::Write, "asking", "/"),
                reason: String::new(),
                call_id: None,
                human_only: false,
            };
            let _ = gate.wait(prompt, context.signal.clone(), None).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
            Ok(ToolResult::ok("after".into()))
        })
    });
    let hangs: Answer = Arc::new(|context, _| {
        Box::pin(async move {
            context.signal.cancelled().await;
            Ok(ToolResult::ok("late".into()))
        })
    });
    let mut asking = fake("asking", asks);
    asking.budget = Some(Duration::from_secs(10));
    let mut hanging = fake("hanging", hangs);
    hanging.budget = Some(Duration::from_secs(10));
    hanging.spec.mutating = true;
    let registry = Registry::new(
        vec![Arc::new(asking), Arc::new(hanging)],
        RegistryOptions::new(tool_limits()),
    );
    let mut context = tool_context(dir.as_ref());
    context.approvals = Some(Arc::new(SlowGate));
    let asked = run(
        registry.as_ref(),
        call("asking", json!({})),
        context.clone(),
    )
    .await;
    assert_eq!(asked.output, "after");
    let hung = run(registry.as_ref(), call("hanging", json!({})), context).await;
    assert_eq!(hung.error.as_deref(), Some("Tool timed out after 10s"));
}

#[tokio::test]
async fn unknown_tools_and_bad_arguments_are_explained() {
    let registry = Registry::new(
        vec![Arc::new(fake("look", says("x")))],
        RegistryOptions::new(tool_limits()),
    );
    let unknown = registry
        .prepare(&call("nothing", json!({})))
        .err()
        .expect("unknown");
    assert_eq!(
        unknown.error.as_deref(),
        Some("Unknown tool: nothing. Available tools: look")
    );
    let parameters: JsonObject = serde_json::from_value(json!({
        "type": "object",
        "properties": { "count": { "type": "integer" } },
        "required": ["count"],
    }))
    .expect("schema");
    let mut strict = fake("count", says("x"));
    strict.spec.parameters = parameters.into();
    let registry = Registry::new(vec![Arc::new(strict)], RegistryOptions::new(tool_limits()));
    let bad = registry
        .prepare(&call("count", json!({})))
        .err()
        .expect("missing");
    assert!(
        bad.error
            .expect("text")
            .contains("- count: Required field is missing")
    );
    let repaired = registry
        .prepare(&call("count", json!({ "count": "3" })))
        .expect("repaired");
    assert_eq!(repaired.call.args["count"], json!(3));
    assert!(repaired.repaired);
}
