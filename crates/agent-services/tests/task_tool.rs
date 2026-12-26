//! `task` as the model of the parent uses it, with subagents whose end a test decides.

use std::path::Path;
use std::sync::{Arc, Mutex};

use fl_base::Abort;
use fl_base::testing::{TempDir, temp_dir};
use fl_delegation::subagents::{
    CreateSubagentRuntimeOptions, SubagentTasks, builtin_subagent_specs, create_subagent_runtime,
};
use fl_events::subagent::{SubagentBudget, SubagentChildResult, SubagentSpec, SubagentUsage};
use fl_events::{Event, EventKind, ToolResult};
use fl_ports::testing::tool_context;
use fl_ports::{SubagentChildRequest, SubagentChildRunner, SubagentHost, ToolContext};
use fl_tools_session::task_tool;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

fn scout(budget: SubagentBudget) -> SubagentSpec {
    let mut spec = builtin_subagent_specs().into_iter().next().unwrap();
    spec.id = "scout".into();
    spec.allowed_tools = Vec::new();
    spec.budget = budget;
    spec.result_schema = json!({
        "type": "object", "properties": { "summary": { "type": "string" } }, "required": ["summary"],
    });
    spec
}

fn answer(text: &str) -> SubagentChildResult {
    SubagentChildResult {
        text: text.into(),
        usage: SubagentUsage {
            input: 20.0,
            output: 5.0,
            ..SubagentUsage::default()
        },
        ..SubagentChildResult::default()
    }
}

fn context(cwd: &Path, budget: SubagentBudget, run_child: SubagentChildRunner) -> ToolContext {
    let runtime = create_subagent_runtime(CreateSubagentRuntimeOptions {
        specs: Some(vec![scout(budget)]),
        definitions: Vec::new(),
        directories: Vec::new(),
        run_child,
        tools: None,
    });
    let mut context = tool_context(cwd);
    context.subagent_runner = Some(runtime.unwrap().factory);
    context
}

async fn call(context: &ToolContext, args: Value) -> ToolResult {
    task_tool().execute(args, context.clone()).await.unwrap()
}

#[tokio::test]
async fn a_subagent_answers_its_parent_and_a_failure_keeps_its_cost() {
    let dir = temp_dir();
    let seen = Arc::<Mutex<Vec<SubagentChildRequest>>>::default();
    let log = seen.clone();
    let run: SubagentChildRunner = Arc::new(move |request| {
        log.lock().unwrap().push(request);
        Box::pin(async { Ok(answer(r#"{"summary":"found"}"#)) })
    });
    let free = context(&dir, SubagentBudget::default(), run.clone());
    let work = json!({ "agent": "scout", "prompt": "inspect", "context": "background" });
    let done = call(&free, work.clone()).await;
    assert_eq!(
        (done.ok, done.output.as_str()),
        (true, r#"{"summary":"found"}"#)
    );
    let data = done.data.unwrap();
    assert_eq!(
        (&data["agent"], &data["data"]),
        (&json!("scout"), &json!({ "summary": "found" }))
    );
    let request = seen.lock().unwrap().remove(0);
    assert_eq!(request.parent_context.as_deref(), Some("background"));
    assert_eq!(request.messages.len(), 1);

    let unknown = call(&free, json!({ "agent": "ghost", "prompt": "x" }))
        .await
        .error
        .unwrap();
    assert!(
        unknown.contains("Unknown subagent: ghost") && unknown.contains("scout"),
        "{unknown}"
    );

    let ten = SubagentBudget {
        max_tokens: Some(10),
        ..SubagentBudget::default()
    };
    let over = call(&context(&dir, ten, run), work.clone()).await;
    assert!(!over.ok && over.error.unwrap().contains("token budget"));
    let data = over.data.unwrap();
    assert_eq!(
        (
            data["usage"]["input"].as_f64(),
            data["usage"]["output"].as_f64()
        ),
        (Some(20.0), Some(5.0))
    );
    assert!(data["error"].as_str().unwrap().contains("token budget"));

    let missing = call(&tool_context(&dir), work.clone()).await.error.unwrap();
    assert!(missing.contains("no subagent runner factory"), "{missing}");

    // Stopping the parent stops the subagent, whatever its factory knows about signals.
    let stop = Abort::new();
    let (cancel, aborted) = (stop.clone(), Arc::<Mutex<bool>>::default());
    let saw = aborted.clone();
    let mut stopped = context(
        &dir,
        SubagentBudget::default(),
        Arc::new(move |request| {
            cancel.cancel();
            *saw.lock().unwrap() = request.signal.is_aborted();
            Box::pin(async { Ok(answer(r#"{"summary":"late"}"#)) })
        }),
    );
    stopped.signal = stop;
    assert!(!call(&stopped, work).await.ok);
    assert!(*aborted.lock().unwrap());
}

#[test]
fn every_operation_names_what_it_misses() {
    let tool = task_tool();
    for (args, missing) in [
        (json!({ "operation": "list" }), None),
        (json!({ "operation": "stop", "id": "child" }), None),
        (
            json!({ "agent": "scout", "prompt": "inspect", "context": "why" }),
            None,
        ),
        (json!({ "operation": "wait" }), Some("id")),
        (json!({ "agent": "scout" }), Some("prompt")),
        (
            json!({ "operation": "peers", "id": "child" }),
            Some("allowPeers"),
        ),
        (
            json!({ "operation": "history", "id": "child", "limit": 11 }),
            Some("limit"),
        ),
    ] {
        let issues = tool
            .refine(args.clone())
            .err()
            .map(|issues| format!("{issues:?}"));
        match missing {
            Some(key) => assert!(issues.unwrap().contains(key), "{args}"),
            None => assert_eq!(issues, None, "{args}"),
        }
    }
}

struct Chat {
    _dir: TempDir,
    context: ToolContext,
    tasks: Arc<SubagentTasks>,
    events: Arc<Mutex<Vec<Event>>>,
    requests: Arc<Mutex<Vec<SubagentChildRequest>>>,
    gate: Arc<Semaphore>,
}

/// A chat whose subagents end when the gate lets them.
fn chat() -> Chat {
    let dir = temp_dir();
    let requests = Arc::<Mutex<Vec<SubagentChildRequest>>>::default();
    let gate = Arc::new(Semaphore::new(0));
    let (seen, open) = (requests.clone(), gate.clone());
    let run: SubagentChildRunner = Arc::new(move |request| {
        let (signal, open) = (request.signal.clone(), open.clone());
        seen.lock().unwrap().push(request);
        Box::pin(async move {
            tokio::select! {
                pass = open.acquire() => pass.unwrap().forget(),
                _ = signal.cancelled() => {}
            }
            Ok(answer(r#"{"summary":"Verified"}"#))
        })
    });
    let mut context = context(&dir, SubagentBudget::default(), run);
    let events = Arc::<Mutex<Vec<Event>>>::default();
    let log = events.clone();
    let tasks = Arc::new(SubagentTasks::new(Arc::new(move |kind: EventKind| {
        log.lock().unwrap().push(Event::new("team", kind));
    })));
    let journal = events.clone();
    context.subagents = Some(tasks.clone());
    context.subagent_journal = Some(Arc::new(move || {
        let events = journal.lock().unwrap().clone();
        Box::pin(async move { Ok(events) })
    }));
    context.log_dir = dir.join("logs").into();
    context.secrets = Arc::new(vec!["hidden-value".into()]);
    Chat {
        _dir: dir,
        context,
        tasks,
        events,
        requests,
        gate,
    }
}

#[tokio::test]
async fn a_parent_pauses_writes_to_reads_and_deletes_its_subagent() {
    let chat = chat();
    let ask = |args: Value| call(&chat.context, args);
    let started = ask(json!({
        "agent": "scout", "prompt": "Check hidden-value", "background": true,
    }))
    .await;
    assert!(started.output.contains("Milo") && started.output.contains("running"));
    while chat.requests.lock().unwrap().is_empty() {
        tokio::task::yield_now().await;
    }
    let paused = ask(json!({ "operation": "pause", "id": "Milo" })).await;
    assert!(paused.output.contains("paused"));
    let sent = json!({ "operation": "send", "id": "Milo", "message": "Inspect source.ts" });
    assert!(ask(sent).await.ok);
    let wait = json!({ "operation": "wait", "id": "Milo" });
    assert!(ask(wait.clone()).await.output.contains("paused"));
    assert!(ask(json!({ "operation": "resume", "id": "Milo" })).await.ok);
    let short = json!({ "operation": "wait", "id": "Milo", "timeoutMs": 5 });
    assert!(ask(short).await.output.contains("running"));
    chat.gate.add_permits(1);
    let done = ask(wait).await;
    assert_eq!(
        (done.ok, done.output.as_str()),
        (true, r#"{"summary":"Verified"}"#)
    );
    assert!(done.notice.unwrap().contains("Milo"));
    assert!(
        !ask(json!({ "operation": "send", "id": "Milo", "message": "Late" }))
            .await
            .ok
    );

    let log = ask(json!({ "operation": "log", "id": "Milo" })).await;
    let text = std::fs::read_to_string(log.full_output_path.unwrap()).unwrap();
    assert!(
        text.contains("Inspect source.ts") && !text.contains("hidden-value"),
        "{text}"
    );
    let line = text.lines().position(|line| line == "## Report").unwrap() + 1;
    assert!(
        log.output.contains(&format!("Line {line} \u{b7} Report")),
        "{}",
        log.output
    );
    assert!(log.output.len() < text.len());
    let part = json!({ "operation": "log", "id": "Milo", "offset": line, "limit": 1 });
    assert!(
        ask(part)
            .await
            .output
            .contains(&format!("{line}  ## Report"))
    );

    // The chat knows its subagents after it is opened again, until they are deleted.
    let journal = || chat.events.lock().unwrap().clone();
    let opened = || SubagentTasks::for_session(Arc::new(|_| {}), &journal(), "team");
    let mut later = chat.context.clone();
    later.subagents = Some(Arc::new(opened()));
    let history = json!({ "operation": "history", "id": "Milo" });
    assert!(
        call(&later, history)
            .await
            .output
            .contains("Inspect source.ts")
    );
    assert!(ask(json!({ "operation": "delete", "id": "Milo" })).await.ok);
    assert_eq!((chat.tasks.list(), opened().list()), (json!([]), json!([])));
}
