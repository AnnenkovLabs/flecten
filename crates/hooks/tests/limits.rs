//! What a hook gets, which events it may stop and how much it may print.

#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::Abort;
#[cfg(unix)]
use fl_base::testing::temp_dir;
use fl_events::approval::{PermissionAction, PermissionPolicy};
use fl_events::hooks::{
    BatchedTool, CompactHookPayload, CompactHookReason, HookDefinition, HookDefinitions, HookInput,
    HookName, HookOutcome, NotificationHookPayload, NotificationLevel, PermissionHookPayload,
    SubagentHookPayload, SubagentPhase, ToolBatchHookPayload,
};
use fl_hooks::create_hook_runner;
use fl_ports::HookRunner;
use fl_proto::hooks::HookConfiguration;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

fn runner(event: HookName, hooks: &Value) -> Arc<dyn HookRunner> {
    let hooks = hooks.as_array().unwrap().iter().map(|hook| HookDefinition {
        configuration: HookConfiguration::parse(hook.clone()).unwrap(),
        source: None,
    });
    let definitions = Arc::new(HookDefinitions::from([(event, hooks.collect())]));
    create_hook_runner(Arc::new(move || Arc::clone(&definitions)), None)
}

fn input() -> HookInput {
    HookInput {
        session_id: "s_test".into(),
        cwd: "/".into(),
        ..HookInput::default()
    }
}

fn tool(name: &str, args: Value) -> HookInput {
    HookInput {
        tool_name: Some(name.into()),
        tool_args: Some(args),
        ..input()
    }
}

fn read() -> HookInput {
    tool("read", json!({}))
}

fn batch(tools: &[(&str, &str)]) -> HookInput {
    let tools = tools.iter().map(|(name, path)| BatchedTool {
        name: (*name).to_owned(),
        args: Some(json!({ "path": path })),
    });
    let tools = ToolBatchHookPayload {
        tools: tools.collect(),
        parallel: true,
    };
    HookInput {
        tool_batch: Some(tools),
        ..input()
    }
}

fn subagent(phase: SubagentPhase) -> HookInput {
    let done = phase == SubagentPhase::Stop;
    let subagent = SubagentHookPayload {
        agent: "scout".into(),
        phase,
        task: None,
        output: done.then(|| "Done".into()),
        ok: done.then_some(true),
    };
    HookInput {
        subagent: Some(subagent),
        ..input()
    }
}

async fn run(event: HookName, hooks: Value, input: HookInput) -> HookOutcome {
    runner(event, &hooks).run(event, input, Abort::new()).await
}

type Bodies = Arc<Mutex<Vec<Value>>>;

/// Answers every request with `body` once `held` is over, and keeps what was posted.
async fn serve(body: String, held: Duration) -> (String, Bodies) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/hook", listener.local_addr().unwrap());
    let bodies = Bodies::default();
    let kept = Arc::clone(&bodies);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (body, kept) = (body.clone(), Arc::clone(&kept));
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                let (mut length, mut line) = (0, String::new());
                while stream.read_line(&mut line).await.unwrap_or(0) > 2 {
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    line.clear();
                }
                let mut posted = vec![0; length];
                stream.read_exact(&mut posted).await.unwrap();
                kept.lock()
                    .unwrap()
                    .push(serde_json::from_slice(&posted).unwrap());
                tokio::time::sleep(held).await;
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all((head + &body).as_bytes()).await;
            });
        }
    });
    (address, bodies)
}

fn answer(value: Value) -> String {
    value.to_string()
}

#[tokio::test]
async fn a_run_keeps_the_place_and_the_name_of_its_hook() {
    let hooks = json!([
        { "command": "true", "enabled": false },
        { "command": "true", "matcher": "write" },
        { "command": "true", "id": "read-context", "name": "Read context" },
    ]);
    let outcome = run(HookName::PreToolUse, hooks, read()).await;
    let mut shown = json!(outcome.runs);
    shown[0].as_object_mut().unwrap().remove("durationMs");
    let expected = json!([{
        "event": "preToolUse", "index": 2, "id": "read-context", "name": "Read context", "ok": true,
        "blocked": false, "exitCode": 0, "timedOut": false, "aborted": false, "outputTruncated": false,
    }]);
    assert_eq!(shown, expected);
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_command_decides_nothing() {
    let script = r#"echo '{"decision":"deny","additionalContext":"ignore me"}'; exit 1"#;
    let hooks = json!([{ "command": script }]);
    let outcome = run(HookName::PreToolUse, hooks, read()).await;
    assert!(!outcome.blocked && outcome.context.is_empty());
    assert_eq!(
        (outcome.runs[0].exit_code, outcome.runs[0].decision),
        (Some(1.0), None)
    );
}

#[tokio::test]
async fn a_command_gets_its_own_variables_and_none_of_the_harness() {
    // Cargo sets this one for a test, as a person may set a key for Flecten.
    assert!(std::env::var("CARGO_PKG_NAME").is_ok());
    let script = if cfg!(windows) {
        r#"if not defined CARGO_PKG_NAME if defined PATH echo {"additionalContext":"|%OWN%|path"}"#
    } else {
        r#"printf '{"additionalContext":"%s|%s|%s"}' "$CARGO_PKG_NAME" "$OWN" "${PATH:+path}""#
    };
    let hooks = json!([{ "command": script, "env": { "OWN": "explicit" } }]);
    let outcome = run(HookName::PreToolUse, hooks, read()).await;
    assert_eq!(outcome.context, ["|explicit|path"], "{:?}", outcome.runs);
}

#[tokio::test]
async fn every_event_posts_its_fields_and_only_some_can_be_denied() {
    let permission = PermissionHookPayload {
        action: PermissionAction::Write,
        policy: PermissionPolicy::Ask,
        tool: None,
        target: Some("a.txt".into()),
        reason: None,
    };
    let compact = CompactHookPayload {
        summary: "short".into(),
        reason: CompactHookReason::Auto,
        tokens_before: None,
        tokens_after: None,
    };
    let notification = NotificationHookPayload {
        level: NotificationLevel::Warning,
        message: "hello".into(),
        code: None,
    };
    for (event, input, fields, blocks) in [
        (
            HookName::Permission,
            HookInput {
                permission: Some(permission),
                ..input()
            },
            json!({ "permission": { "action": "write", "policy": "ask", "target": "a.txt" } }),
            true,
        ),
        (
            HookName::Compact,
            HookInput {
                compact: Some(compact),
                ..input()
            },
            json!({ "compact": { "summary": "short", "reason": "auto" } }),
            true,
        ),
        (
            HookName::Notification,
            HookInput {
                notification: Some(notification),
                ..input()
            },
            json!({ "notification": { "level": "warning", "message": "hello" } }),
            false,
        ),
        (
            HookName::Subagent,
            subagent(SubagentPhase::Start),
            json!({ "subagent": { "agent": "scout", "phase": "start" } }),
            true,
        ),
        // Its work is done, so nothing is left to deny.
        (
            HookName::Subagent,
            subagent(SubagentPhase::Stop),
            json!({ "subagent": { "agent": "scout", "phase": "stop", "output": "Done", "ok": true } }),
            false,
        ),
        (
            HookName::ToolBatch,
            batch(&[("read", "a.ts")]),
            json!({ "toolBatch": { "tools": [{ "name": "read", "args": { "path": "a.ts" } }], "parallel": true } }),
            true,
        ),
        (
            HookName::SessionEnd,
            HookInput {
                stop_reason: Some("end".into()),
                ..input()
            },
            json!({ "stopReason": "end" }),
            false,
        ),
    ] {
        let deny = answer(
            json!({ "decision": "deny", "reason": "Not now", "additionalContext": "A note" }),
        );
        let (url, posted) = serve(deny, Duration::ZERO).await;
        let outcome = run(event, json!([{ "type": "http", "url": url }]), input).await;
        let name = event.as_str();
        assert_eq!(
            (outcome.blocked, outcome.reason.is_some()),
            (blocks, blocks),
            "{name}"
        );
        assert_eq!(outcome.context, ["A note"], "{name}");
        assert_eq!(json!(outcome.runs[0].decision), "deny", "{name}");
        assert_eq!(
            (outcome.runs[0].ok, outcome.runs[0].blocked),
            (!blocks, Some(blocks)),
            "{name}"
        );
        let mut expected = json!({ "event": name, "sessionId": "s_test", "cwd": "/" });
        expected
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        assert_eq!(posted.lock().unwrap()[0], expected);
    }
}

#[tokio::test]
async fn an_event_that_can_be_denied_waits_for_its_background_hook() {
    let hooks = json!([{ "command": "exit 2", "async": true }]);
    let outcome = run(HookName::PreToolUse, hooks, tool("bash", json!({}))).await;
    assert!(outcome.blocked && outcome.runs.len() == 1);
}

#[tokio::test]
async fn conditions_compare_the_whole_event() {
    let command = |matcher: Value| json!({ "command": "true", "matcher": matcher });
    let matched = async |event, matchers: [Value; 2], input| {
        let hooks: Vec<Value> = matchers.into_iter().map(command).collect();
        let outcome = run(event, json!(hooks), input).await;
        outcome.runs.iter().map(|run| run.index).collect::<Vec<_>>()
    };
    let git = [
        json!({ "command": "git status" }),
        json!({ "commandPrefix": "git status" }),
    ];
    let called = tool("bash", json!({ "command": "git status --short" }));
    assert_eq!(matched(HookName::PreToolUse, git, called).await, [1]);
    assert_eq!(
        matched(HookName::SessionStart, [json!("bash"), json!("*")], input()).await,
        [1]
    );
    // Every condition holds for one and the same tool of a batch.
    let files = [
        json!({ "tool": "read", "path": "src/a.ts" }),
        json!({ "tool": "write", "path": "src/a.ts" }),
    ];
    let called = batch(&[("read", "src/a.ts"), ("write", "src/b.ts")]);
    assert_eq!(matched(HookName::ToolBatch, files, called).await, [0]);
}

#[tokio::test]
async fn too_much_text_is_a_failure_both_ways() {
    let (url, posted) = serve(
        answer(json!({ "decision": "allow" })) + &" ".repeat(70_000),
        Duration::ZERO,
    )
    .await;
    let strict = json!([{ "type": "http", "url": url, "failClosed": true }]);
    let answered = run(HookName::PreToolUse, strict.clone(), read()).await;
    let error = answered.runs[0].error.clone().unwrap();
    assert!(
        answered.blocked && error.contains("output exceeds"),
        "{error}"
    );
    assert_eq!(answered.runs[0].output_truncated, Some(true));
    let long = HookInput {
        tool_output: Some("x".repeat(70_000)),
        ..read()
    };
    let asked = run(HookName::PreToolUse, strict, long).await;
    let error = asked.runs[0].error.clone().unwrap();
    assert!(
        asked.blocked && error.contains("request exceeds"),
        "{error}"
    );
    assert_eq!(posted.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn secrets_are_masked_before_the_text_is_cut() {
    let secret = "configured-credential-that-is-not-a-known-token-format";
    let text = format!("{}{secret}{}", "x".repeat(3960), "y".repeat(100));
    let (url, _) = serve(answer(json!({ "additionalContext": text })), Duration::ZERO).await;
    let hooks = json!([{ "type": "http", "url": url, "headers": { "x-custom-key": secret } }]);
    let outcome = run(HookName::PreToolUse, hooks, read()).await;
    assert!(outcome.context[0].contains("[redacted]"));
    assert!(
        !outcome.runs[0]
            .output
            .as_deref()
            .unwrap()
            .contains(&secret[..8])
    );
    assert_eq!(outcome.runs[0].output_truncated, Some(true));
}

#[tokio::test]
async fn an_endpoint_has_a_limit_of_time() {
    let (url, _) = serve(
        answer(json!({ "decision": "deny" })),
        Duration::from_secs(5),
    )
    .await;
    let hooks = json!([{ "type": "http", "url": url, "timeoutMs": 100 }]);
    let outcome = run(HookName::PreToolUse, hooks, read()).await;
    assert!(!outcome.blocked);
    assert_eq!(outcome.runs[0].error.as_deref(), Some("hook timed out"));
}

#[cfg(unix)]
#[tokio::test]
async fn a_stop_ends_a_running_hook_and_one_that_waits_for_its_turn() {
    let dir = temp_dir();
    let mark = dir.join("started");
    let script = format!("echo x >> '{}'; sleep 30", mark.display());
    let hooks = runner(
        HookName::PreToolUse,
        &json!([{ "command": script, "timeoutMs": 60_000 }]),
    );
    let (first, second) = (Abort::new(), Abort::new());
    let running = tokio::spawn(hooks.run(HookName::PreToolUse, read(), first.clone()));
    let waited = AtomicUsize::new(0);
    while !mark.exists() {
        assert!(waited.fetch_add(1, SeqCst) < 500);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let waiting = hooks.run(HookName::PreToolUse, read(), second.clone());
    second.abort(fl_base::Error::cancelled());
    let stopped = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .unwrap();
    assert_eq!(
        (stopped.runs[0].ok, stopped.runs[0].aborted),
        (false, Some(true))
    );
    first.abort(fl_base::Error::cancelled());
    let ended = tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ended.runs[0].error.as_deref(), Some("hook aborted"));
    assert_eq!(ended.runs[0].aborted, Some(true));
    assert_eq!(std::fs::read_to_string(mark).unwrap(), "x\n");
}
