//! How long a call may take, how often it is tried and what is kept of its output.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::approval::{
    ApprovalChoice, ApprovalOutcome, ApprovalPrompt, ApprovalResolver, PermissionAction,
    PermissionRequest,
};
use fl_events::{ToolCall, ToolResult};
use fl_ports::testing::{Answer, FakeTool, tool_context, tool_limits};
use fl_ports::{ApprovalGate, PermissionEngine, Tool, ToolContext, ToolLoading, ToolRegistry};
use fl_tools_session::{MAX_LOADED_TOOLS, Registry, RegistryOptions, task_tool, tool_retry_delay};
use serde_json::{Value, json};

fn call(name: &str, args: Value) -> ToolCall {
    ToolCall {
        id: "call-1".into(),
        name: name.into(),
        args,
        extra_content: None,
    }
}

async fn run(tool: Arc<dyn Tool>, context: ToolContext) -> ToolResult {
    let name = tool.spec().name.clone();
    let registry = Registry::new(vec![tool], RegistryOptions::new(tool_limits()));
    let prepared = registry
        .prepare(&call(&name, json!({})))
        .unwrap_or_else(|_| panic!("a call"));
    registry.run(prepared, context).await
}

/// Counts its runs and answers with `result` each time, after `before`.
fn counted(result: ToolResult, runs: &Arc<AtomicUsize>, before: fn(&ToolContext)) -> Arc<dyn Tool> {
    let runs = runs.clone();
    Arc::new(FakeTool {
        answer: Arc::new(move |_, context| {
            runs.fetch_add(1, Ordering::Relaxed);
            before(&context);
            let result = result.clone();
            Box::pin(async move { Ok(result) })
        }),
        ..FakeTool::new("probe", "")
    })
}

#[tokio::test(start_paused = true)]
async fn only_failures_that_can_pass_are_tried_again() {
    let dir = fl_base::testing::temp_dir();
    for (data, expected) in [
        (json!({ "errorKind": "transient" }), 3),
        (json!({ "status": 503 }), 3),
        (json!({ "status": 400 }), 1),
        (json!({ "status": 429 }), 1),
        (json!({ "errorKind": "validation" }), 1),
        (json!({ "errorKind": "permission" }), 1),
        (json!({ "errorKind": "timeout" }), 1),
        (json!({ "errorKind": "aborted" }), 1),
        (json!({ "errorKind": "client" }), 1),
    ] {
        let runs = Arc::new(AtomicUsize::new(0));
        let failed = ToolResult {
            error: Some("failed".into()),
            data: Some(data.clone()),
            ..ToolResult::default()
        };
        let result = run(counted(failed.clone(), &runs, |_| ()), tool_context(&dir)).await;
        assert!(!result.ok);
        assert_eq!(runs.swap(0, Ordering::Relaxed), expected, "{data}");
        let stopped = counted(failed, &runs, |context| context.signal.cancel());
        let context = tool_context(&dir);
        let signal = context.signal.clone();
        let running = run(stopped, context);
        signal.cancel();
        assert_eq!(running.await.error.as_deref(), Some("Tool aborted"));
    }
    // A wait the failed call names is sat out before the next attempt.
    let limited = ToolResult {
        error: Some("failed".into()),
        data: Some(json!({ "errorKind": "transient", "retryAfterMs": 5000 })),
        ..ToolResult::default()
    };
    let started = tokio::time::Instant::now();
    let runs = Arc::new(AtomicUsize::new(0));
    run(counted(limited, &runs, |_| ()), tool_context(&dir)).await;
    assert_eq!(started.elapsed().as_secs(), 10);
    for attempt in 1..=20 {
        let (low, high) = (
            tool_retry_delay(attempt, 0.0),
            tool_retry_delay(attempt, 1.0),
        );
        assert!(Duration::from_millis(50) <= low && low <= high, "{attempt}");
        assert!(high <= Duration::from_millis(400), "{attempt}");
    }
    assert_eq!(tool_retry_delay(2, 0.0), 2 * tool_retry_delay(1, 0.0));
    assert!(tool_retry_delay(1, 1.0) > tool_retry_delay(1, 0.0));
}

#[tokio::test]
async fn the_whole_output_is_kept_without_secrets_under_a_name_of_its_own() {
    let dir = fl_base::testing::temp_dir();
    let secret = "sk-abcdefghijklmnop";
    let text: Vec<String> = (0..40)
        .map(|line| format!("line {line} {secret}"))
        .collect();
    let tool: Arc<dyn Tool> = Arc::new(FakeTool::new("echo", &text.join("\n")));
    let mut limits = tool_limits();
    (limits.max_output_bytes, limits.max_output_lines) = (2000, 20);
    let registry = Registry::new(vec![tool], RegistryOptions::new(limits));
    let mut paths = Vec::new();
    for _ in 0..2 {
        let prepared = registry
            .prepare(&call("echo", json!({})))
            .unwrap_or_else(|_| panic!("a call"));
        let result = registry.run(prepared, tool_context(&dir)).await;
        let path = result.full_output_path.expect("a log");
        assert!(
            result
                .trailer
                .is_some_and(|line| line.contains(&format!("[full output: {path}]")))
        );
        assert!(!result.output.contains("line 20 "), "{}", result.output);
        let log = std::fs::read_to_string(&path).expect("a log");
        assert!(log.contains("line 20 ") && log.contains("line 39 ") && !log.contains(secret));
        assert!(path.contains("echo") && path.contains("call-1"), "{path}");
        paths.push(path);
    }
    assert_ne!(paths[0], paths[1]);
}

#[tokio::test]
async fn the_tools_loaded_first_give_way_past_the_limit() {
    let dir = fl_base::testing::temp_dir();
    let names: Vec<String> = (0..MAX_LOADED_TOOLS + 9)
        .map(|n| format!("mcp_test_{n}"))
        .collect();
    let tool = |name: &String| {
        let mut tool = FakeTool::new(name, "");
        tool.spec.loading = Some(ToolLoading::Rare);
        Arc::new(tool) as Arc<dyn Tool>
    };
    let mut options = RegistryOptions::new(tool_limits());
    options.deferred = true;
    let registry = Registry::new(names.iter().map(tool).collect(), options);
    for wanted in [
        &names[..MAX_LOADED_TOOLS],
        &names[MAX_LOADED_TOOLS..MAX_LOADED_TOOLS + 2],
    ] {
        let search = call("tool_search", json!({ "names": wanted }));
        let prepared = registry
            .prepare(&search)
            .unwrap_or_else(|_| panic!("a search"));
        assert!(registry.run(prepared, tool_context(&dir)).await.ok);
    }
    assert_eq!(registry.loaded_tools(), names[2..MAX_LOADED_TOOLS + 2]);
}

/// Allows a request after the seconds that its folder names, or never.
struct Slow;

impl ApprovalGate for Slow {
    fn wait(
        &self,
        prompt: ApprovalPrompt,
        signal: Abort,
        _: Option<Arc<dyn PermissionEngine>>,
    ) -> BoxFuture<'static, Result<ApprovalOutcome>> {
        let time = Duration::from_secs(prompt.request.cwd.parse().expect("seconds"));
        Box::pin(async move {
            let waited = signal.sleep(time).await;
            let by = if waited.is_ok() {
                ApprovalResolver::User
            } else {
                ApprovalResolver::Aborted
            };
            Ok(ApprovalOutcome {
                choice: ApprovalChoice::AllowOnce,
                by,
                feedback: None,
            })
        })
    }
}

async fn ask(context: ToolContext, seconds: u64) -> Result<ApprovalOutcome> {
    let request =
        PermissionRequest::new(PermissionAction::Mcp, "desktop_start", &seconds.to_string());
    let prompt = ApprovalPrompt {
        id: seconds.to_string(),
        request,
        reason: String::new(),
        call_id: None,
        human_only: false,
    };
    let gate = context.approvals.clone().expect("a gate");
    gate.wait(prompt, context.signal.clone(), None).await
}

/// A tool with ten seconds of its own.
struct Brief(FakeTool);

impl Tool for Brief {
    fn spec(&self) -> &fl_ports::ToolSpec {
        self.0.spec()
    }
    fn timeout(&self, _: &Value, _: &ToolContext) -> Option<Duration> {
        Some(Duration::from_secs(10))
    }
    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        self.0.execute(args, context)
    }
}

fn brief(name: &str, answer: Answer) -> Arc<dyn Tool> {
    let mut tool = FakeTool {
        answer,
        ..FakeTool::new(name, "")
    };
    tool.spec.mutating = true;
    Arc::new(Brief(tool))
}

#[tokio::test(start_paused = true)]
async fn no_call_around_a_question_runs_out_of_time_while_the_person_thinks() {
    let dir = fl_base::testing::temp_dir();
    // The inner call asks twice at once and works on for `work` seconds; two calls stand around it.
    let nested = |work: u64| {
        let inner = brief(
            "desktop_start",
            Arc::new(move |_, context| {
                Box::pin(async move {
                    let both = tokio::join!(ask(context.clone(), 5), ask(context.clone(), 40));
                    both.0?;
                    both.1?;
                    context.signal.sleep(Duration::from_secs(work)).await?;
                    Ok(ToolResult::ok("started".into()))
                })
            }),
        );
        ["capability", "module"]
            .into_iter()
            .fold(inner, |tool, name| {
                brief(
                    name,
                    Arc::new(move |_, context| {
                        let tool = tool.clone();
                        Box::pin(async move { Ok(run(tool, context).await) })
                    }),
                )
            })
    };
    let mut context = tool_context(&dir);
    context.approvals = Some(Arc::new(Slow));
    let allowed = run(nested(9), context.clone()).await;
    assert_eq!((allowed.ok, allowed.output.as_str()), (true, "started"));
    // Without a question left, the time of a call that hangs runs out.
    let hangs = run(nested(11), context.clone()).await;
    assert_eq!(hangs.data.expect("data")["errorKind"], "timeout");
    // A stop does not wait for the person.
    let stopped = run(nested(1), context.clone());
    let stop = async {
        tokio::time::sleep(Duration::from_secs(20)).await;
        context.signal.cancel();
    };
    let (stopped, ()) = tokio::join!(stopped, stop);
    assert_eq!(stopped.data.expect("data")["errorKind"], "aborted");
}

#[test]
fn a_call_that_waits_for_a_subagent_outlasts_the_wait() {
    let context = tool_context(&std::env::temp_dir());
    let args = json!({ "operation": "wait", "timeoutMs": 15_000 });
    assert_eq!(
        task_tool().timeout(&args, &context),
        Some(Duration::from_secs(20))
    );
}
