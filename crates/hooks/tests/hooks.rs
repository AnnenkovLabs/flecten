use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_events::approval::{PermissionAction, PermissionPolicy};
use fl_events::hooks::{
    HookDefinition, HookDefinitions, HookInput, HookName, HookOutcome, PermissionHookPayload,
};
use fl_hooks::{create_hook_runner, hook_matches};
use fl_proto::hooks::{HookConfiguration, HookRun};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn hook(fields: Value) -> HookDefinition {
    HookDefinition {
        configuration: HookConfiguration::parse(fields).unwrap(),
        source: None,
    }
}

fn command(command: &str) -> HookDefinition {
    hook(json!({ "command": command }))
}

fn input(cwd: &Path, tool: &str) -> HookInput {
    HookInput {
        session_id: "s_test".into(),
        cwd: cwd.to_string_lossy().into_owned(),
        tool_name: Some(tool.into()),
        ..HookInput::default()
    }
}

async fn run(
    event: HookName,
    hooks: Vec<HookDefinition>,
    input: HookInput,
    signal: Abort,
) -> HookOutcome {
    let definitions = Arc::new(HookDefinitions::from([(event, hooks)]));
    let runner = create_hook_runner(Arc::new(move || Arc::clone(&definitions)), None);
    runner.run(event, input, signal).await
}

async fn pre(definition: HookDefinition) -> HookOutcome {
    let dir = temp_dir();
    let input = input(&dir, "bash");
    run(HookName::PreToolUse, vec![definition], input, Abort::new()).await
}

#[cfg(unix)]
fn closed(command: &str, timeout: u64) -> HookDefinition {
    hook(json!({ "command": command, "timeoutMs": timeout, "failClosed": true }))
}

#[cfg(unix)]
#[tokio::test]
async fn a_command_reads_the_request_and_adds_context() {
    let outcome = pre(command(
        r#"read line; case "$line" in *'"toolName":"bash"'*'"event":"preToolUse"'*) 
           printf '{"additionalContext":"%s %s","updatedInput":{"a":1}}' "$FLECTEN_HOOK_EVENT" "$FLECTEN";; esac"#,
    ))
    .await;
    assert_eq!(outcome.context, ["preToolUse 1"]);
    assert_eq!(outcome.updated_input.unwrap()["a"], 1);
    assert!(outcome.runs[0].ok && !outcome.blocked);
}

#[tokio::test]
async fn exit_two_denies_and_stops_the_later_hooks() {
    let dir = temp_dir();
    let deny = if cfg!(windows) {
        "echo no>&2& exit 2"
    } else {
        "echo no >&2; exit 2"
    };
    let hooks = vec![command(deny), command("true")];
    let at = input(&dir, "bash");
    let outcome = run(HookName::PreToolUse, hooks, at, Abort::new()).await;
    assert!(outcome.blocked);
    assert_eq!(outcome.reason.as_deref(), Some("no"));
    assert_eq!(outcome.runs.len(), 1);
}

#[cfg(unix)]
#[tokio::test]
async fn failures_block_only_fail_closed_hooks() {
    let cases = [
        ("exit 1", "hook exited with code 1"),
        ("echo nonsense", "invalid hook JSON"),
        (r#"echo '{"decision":"maybe"}'"#, "invalid hook response"),
        (r#"echo '{"extra":1}'"#, "invalid hook response"),
        ("head -c 70000 /dev/zero", "hook output exceeds 65536 bytes"),
        ("sleep 5", "hook timed out"),
    ];
    for (script, error) in cases {
        let open = pre(hook(json!({ "command": script, "timeoutMs": 2000 }))).await;
        assert!(!open.blocked, "{script}");
        assert!(
            open.runs[0].error.as_deref().unwrap().starts_with(error),
            "{script}"
        );
        let strict = pre(closed(script, 2000)).await;
        assert!(strict.blocked, "{script}");
        assert!(strict.reason.unwrap().contains("failed closed"));
    }
    let dir = temp_dir();
    let at = input(&dir, "bash");
    let hooks = vec![closed("exit 1", 2000)];
    let notice = run(HookName::Notification, hooks, at, Abort::new()).await;
    assert!(!notice.blocked && !notice.runs[0].ok);
}

#[tokio::test]
async fn a_stopped_signal_runs_nothing_and_says_so() {
    let dir = temp_dir();
    let signal = Abort::new();
    signal.abort(fl_base::Error::cancelled());
    let at = input(&dir, "bash");
    let outcome = run(
        HookName::PreToolUse,
        vec![command("touch mark")],
        at,
        signal,
    )
    .await;
    assert_eq!(outcome.runs[0].error.as_deref(), Some("hook aborted"));
    assert!(!dir.join("mark").exists());
}

#[tokio::test]
async fn a_left_behind_process_is_killed_with_the_hook() {
    let started = std::time::Instant::now();
    let outcome = pre(command("setsid sleep 30 & true")).await;
    assert!(outcome.runs[0].ok, "{:?}", outcome.runs[0]);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn secrets_of_the_hook_are_masked_in_what_it_prints() {
    let outcome = pre(hook(json!({
        "command": "echo \"value $API_TOKEN\"",
        "env": { "API_TOKEN": "very-private-value-123" },
        "responseFormat": "text",
    })))
    .await;
    assert!(
        !outcome.runs[0]
            .output
            .as_deref()
            .unwrap()
            .contains("very-private")
    );
}

#[tokio::test]
async fn a_background_hook_reports_later() {
    let dir = temp_dir();
    let definitions = Arc::new(HookDefinitions::from([(
        HookName::PostToolUse,
        vec![hook(json!({ "command": "true", "async": true }))],
    )]));
    let (send, mut receive) = tokio::sync::mpsc::unbounded_channel::<HookRun>();
    let send = Mutex::new(send);
    let runner = create_hook_runner(
        Arc::new(move || Arc::clone(&definitions)),
        Some(Arc::new(move |run| drop(send.lock().unwrap().send(run)))),
    );
    let outcome = runner
        .run(HookName::PostToolUse, input(&dir, "read"), Abort::new())
        .await;
    assert!(outcome.runs.is_empty());
    assert_eq!(receive.recv().await.unwrap().is_async, Some(true));
}

/// Answers one request with `response` and returns the address.
async fn serve(response: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/hook", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0; 4096];
        let _ = stream.read(&mut request).await;
        let _ = stream.write_all(response.as_bytes()).await;
    });
    address
}

#[tokio::test]
async fn an_endpoint_answers_like_a_command() {
    let ok = serve(
        "HTTP/1.1 200 OK\r\ncontent-length: 23\r\nconnection: close\r\n\r\n{\"decision\":\"deny\"}    ",
    )
    .await;
    let denied = pre(hook(json!({ "type": "http", "url": ok }))).await;
    assert!(denied.blocked);

    let down = serve("HTTP/1.1 503 Down\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").await;
    let failed = pre(hook(json!({ "type": "http", "url": down }))).await;
    assert_eq!(failed.runs[0].error.as_deref(), Some("hook HTTP 503"));
}

#[test]
fn matchers_compare_tools_paths_and_commands() {
    let dir = temp_dir();
    let matches = |matcher: Value, tool: &str, args: Value| {
        let mut at = input(&dir, tool);
        at.tool_args = Some(args);
        hook_matches(
            &hook(json!({ "command": "x", "matcher": matcher })).configuration,
            &at,
        )
    };
    let git = json!({ "tool": "bash", "commandPrefix": "git status" });
    assert!(matches(
        git.clone(),
        "bash",
        json!({ "command": "git status --short" })
    ));
    assert!(!matches(
        git.clone(),
        "bash",
        json!({ "command": "git statusx" })
    ));
    assert!(!matches(git, "read", json!({ "command": "git status" })));
    let file = json!({ "path": "src/a.ts" });
    let absolute = dir.join("src/a.ts");
    assert!(matches(
        file.clone(),
        "read",
        json!({ "file_path": absolute })
    ));
    assert!(!matches(file, "read", json!({ "path": "src/ab.ts" })));
    let folder = json!({ "pathPrefix": "src/" });
    assert!(matches(
        folder.clone(),
        "read",
        json!({ "paths": ["src/x/y"] })
    ));
    assert!(!matches(folder, "read", json!({ "path": "srcx" })));
    assert!(!matches(json!("ba*"), "bash", json!({})));

    let mut asked = input(&dir, "bash");
    asked.permission = Some(PermissionHookPayload {
        action: PermissionAction::Shell,
        policy: PermissionPolicy::Ask,
        tool: None,
        target: Some("rm x".into()),
        reason: None,
    });
    let matcher = json!({ "command": "x", "matcher": { "command": "rm x" } });
    assert!(hook_matches(&hook(matcher).configuration, &asked));
}

#[test]
fn a_path_condition_sees_the_files_of_a_patch() {
    let dir = temp_dir();
    let guard = hook(json!({ "command": "x", "matcher": { "pathPrefix": ".secrets" } }));
    let matches = |body: &str| {
        let mut at = input(&dir, "apply_patch");
        let patch = format!("*** Begin Patch\n{body}\n*** End Patch");
        at.tool_args = Some(json!({ "patch": patch }));
        hook_matches(&guard.configuration, &at)
    };
    assert!(matches("*** Add File: .secrets/key\n+x"));
    assert!(matches("*** Delete File: src/../.secrets/key"));
    assert!(matches(
        "*** Update File: a.txt\n*** Move to: .secrets/a.txt\n@@\n-a\n+b"
    ));
    assert!(!matches("*** Add File: src/a.ts\n+.secrets/key"));
}

#[cfg(unix)]
#[test]
fn a_link_does_not_hide_a_file_from_its_guard() {
    let dir = temp_dir();
    std::fs::create_dir(dir.join(".secrets")).unwrap();
    std::fs::write(dir.join(".secrets/key"), "k").unwrap();
    std::os::unix::fs::symlink(dir.join(".secrets"), dir.join("notes")).unwrap();
    let matches = |matcher: Value, path: &str| {
        let guard = hook(json!({ "command": "x", "matcher": matcher }));
        let mut at = input(&dir, "write");
        at.tool_args = Some(json!({ "path": path }));
        hook_matches(&guard.configuration, &at)
    };
    assert!(matches(json!({ "pathPrefix": ".secrets" }), "notes/new"));
    assert!(matches(json!({ "path": ".secrets/key" }), "notes/key"));
    assert!(matches(json!({ "pathPrefix": "notes" }), "notes/key"));
    assert!(!matches(json!({ "pathPrefix": ".secrets" }), "other/key"));
}
