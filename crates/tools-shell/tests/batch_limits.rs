//! How a script ends, and what ends with it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use fl_base::{Abort, BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::approval::{
    ApprovalChoice, ApprovalOutcome, ApprovalPrompt, ApprovalResolver, PermissionAction,
    PermissionRequest,
};
use fl_ports::{ApprovalGate, PermissionEngine, Tool};
use fl_tools_shell::batch_exec_tool;
use serde_json::json;

use crate::support::{Direct, PATIENCE, Place, answering, data, pid_in, place, until_dead};

fn place_with_tools(tools: Vec<Arc<dyn Tool>>) -> Place {
    let mut place = place();
    place.context.tools = Some(Arc::new(Direct(tools)));
    place
}

fn runner_files(place: &Place) -> usize {
    let folder = place.dir.join("scratch/batch-exec");
    std::fs::read_dir(folder).map_or(0, |files| files.count())
}

const LEAVES_A_CHILD: &str = r#"
  const child = Bun.spawn(["sleep", "60"], { stdout: "inherit", stderr: "inherit" });
  await Bun.write("child", String(child.pid));
"#;

#[tokio::test]
async fn a_script_that_takes_too_long_ends_with_everything_it_started() {
    let stopped = Arc::new(AtomicBool::new(false));
    let seen = stopped.clone();
    let slow = answering("slow", move |_, context| {
        let seen = seen.clone();
        Box::pin(async move {
            context.signal.cancelled().await;
            seen.store(true, Ordering::Relaxed);
            Ok(ToolResult::default())
        })
    });
    let place = place_with_tools(vec![slow]);
    let batch = batch_exec_tool(Vec::new());
    let code = format!("{LEAVES_A_CHILD} console.log('begun'); await callTool('slow');");
    let started = Instant::now();
    let late = place
        .call(&batch, json!({ "code": code, "timeoutMs": 2500 }))
        .await;
    assert!(started.elapsed() < PATIENCE / 2);
    assert_eq!(
        late.error.as_deref(),
        Some("batch_exec timed out after 2500ms.")
    );
    assert_eq!(late.output, "begun");
    assert!(
        stopped.load(Ordering::Relaxed),
        "the inner call was told to stop"
    );
    assert_eq!(runner_files(&place), 0);
    until_dead(pid_in(&place.dir.join("child")).await).await;
}

/// A person who takes longer to answer than the script may run.
struct Late;

impl ApprovalGate for Late {
    fn wait(
        &self,
        _prompt: ApprovalPrompt,
        _signal: Abort,
        _authority: Option<Arc<dyn PermissionEngine>>,
    ) -> BoxFuture<'static, Result<ApprovalOutcome>> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_millis(3000)).await;
            Ok(ApprovalOutcome {
                choice: ApprovalChoice::AllowOnce,
                by: ApprovalResolver::User,
                feedback: None,
            })
        })
    }
}

#[tokio::test]
async fn waiting_for_a_permission_does_not_use_up_the_time_of_a_script() {
    let asks = answering("asks", |_, context| {
        Box::pin(async move {
            let approvals = context.approvals.expect("approvals");
            let signal = context.signal.clone();
            let prompt = ApprovalPrompt {
                id: "a".to_owned(),
                request: PermissionRequest::new(PermissionAction::Shell, "asks", "/"),
                reason: String::new(),
                call_id: None,
                human_only: false,
            };
            approvals.wait(prompt, signal, None).await?;
            Ok(ToolResult::ok("allowed".to_owned()))
        })
    });
    let mut place = place_with_tools(vec![asks]);
    place.context.approvals = Some(Arc::new(Late));
    let code = "return (await callTool('asks')).output;";
    let done = place
        .call(
            &batch_exec_tool(Vec::new()),
            json!({ "code": code, "timeoutMs": 2500 }),
        )
        .await;
    assert!(done.ok, "{done:?}");
    assert_eq!(done.output, "allowed");
}

#[tokio::test]
async fn a_child_left_behind_does_not_hold_the_result() {
    let place = place_with_tools(Vec::new());
    let code = format!("{LEAVES_A_CHILD} child.unref(); return 'done';");
    let done = place
        .call(&batch_exec_tool(Vec::new()), json!({ "code": code }))
        .await;
    assert!(done.ok, "{done:?}");
    assert_eq!(done.output, "done");
    until_dead(pid_in(&place.dir.join("child")).await).await;
}

#[tokio::test]
async fn an_abort_ends_the_script() {
    let place = place_with_tools(Vec::new());
    let batch = batch_exec_tool(Vec::new());
    let code = format!("{LEAVES_A_CHILD} await Bun.sleep(60_000);");
    let run = place.call(&batch, json!({ "code": code, "timeoutMs": 60_000 }));
    let stop = async {
        let pid = pid_in(&place.dir.join("child")).await;
        place.context.signal.cancel();
        pid
    };
    let (stopped, pid) = tokio::join!(run, stop);
    assert_eq!(stopped.error.as_deref(), Some("batch_exec aborted."));
    until_dead(pid).await;
    let refused = place.call(&batch, json!({ "code": "return 1" })).await;
    assert_eq!(
        refused.error.as_deref(),
        Some("batch_exec aborted before start.")
    );
}

#[tokio::test]
async fn calls_that_nobody_waited_for_still_finish_and_only_some_run_at_once() {
    let running = Arc::new(AtomicUsize::new(0));
    let (most, total) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (now, high, all) = (running.clone(), most.clone(), total.clone());
    let edit = answering("edit", move |args, _| {
        let (now, high, all) = (now.clone(), high.clone(), all.clone());
        Box::pin(async move {
            high.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(20)).await;
            now.fetch_sub(1, Ordering::SeqCst);
            all.fetch_add(1, Ordering::SeqCst);
            Ok(ToolResult {
                data: Some(args),
                ..ToolResult::ok("edited".to_owned())
            })
        })
    });
    let place = place_with_tools(vec![edit]);
    let code =
        "for (let i = 0; i < 100; i += 1) callTool('edit', { path: 'f' + i }).catch(() => {});";
    let done = place
        .call(&batch_exec_tool(Vec::new()), json!({ "code": code }))
        .await;
    assert!(done.ok, "{done:?}");
    assert_eq!(total.load(Ordering::SeqCst), 100);
    assert_eq!(data(&done, "edited").as_array().unwrap().len(), 100);
    assert!((2..=32).contains(&most.load(Ordering::SeqCst)));
}
