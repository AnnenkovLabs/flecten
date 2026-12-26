//! Local servers. The program is this test binary, started again with `MCP_TEST` set.

use std::io::{BufRead, Write, stderr, stdin, stdout};
use std::path::Path;
use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_events::mcp_status::McpServerState::{Degraded, Failed, Ready};
use fl_mcp::{McpElicitationBroker, McpElicitationMode, McpSessionOptions, connect_mcp_servers};
use fl_proto::mcp::McpProblemKind;
use serde_json::{Value, json};

use crate::support::{
    call, connect, object, plain_tool, servers, state, text_result, tool, tool_names, until,
};

fn send(message: Value) {
    let mut out = stdout().lock();
    writeln!(out, "{message}").unwrap();
    out.flush().unwrap();
}

fn set(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

fn tools(grown: bool) -> Value {
    let properties = json!({"text": {"type": "string"}});
    let mut tools = vec![
        json!({"name": "echo", "inputSchema": {"type": "object", "properties": properties, "required": ["text"]}}),
        plain_tool("crash"),
        plain_tool("fail"),
        plain_tool("grow"),
        plain_tool("ask"),
        plain_tool("pid"),
        json!({"name": "write", "inputSchema": {"type": "object"}, "outputSchema": {
            "type": "object", "properties": {"accepted": {"type": "boolean"}}, "required": ["accepted"]
        }}),
        json!({"name": "huge", "inputSchema": {"type": "object", "description": "x".repeat(200_000)}}),
    ];
    if grown {
        tools.push(plain_tool("dynamic"));
    }
    json!({"tools": tools})
}

fn answer(request: &Value, grown: &mut bool) -> Value {
    let params = &request["params"];
    match request["method"].as_str().unwrap() {
        "initialize" => json!({
            "protocolVersion": "2025-06-18", "instructions": "Use echo",
            "capabilities": {"tools": {"listChanged": true}},
            "serverInfo": {"name": "local", "version": "1.0.0"}
        }),
        "tools/list" => tools(*grown),
        "tools/call" => match params["name"].as_str().unwrap() {
            "echo" => text_result(&format!(
                "echo: {}",
                params["arguments"]["text"].as_str().unwrap()
            )),
            "fail" => {
                json!({"content": [{"type": "text", "text": "expected failure"}], "isError": true})
            }
            "write" => json!({
                "content": [{"type": "text", "text": "written"}], "structuredContent": {"accepted": "yes"}
            }),
            "grow" => {
                *grown = true;
                send(json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}));
                text_result("ok")
            }
            "crash" => {
                stderr().write_all(b"last words\n").unwrap();
                std::process::exit(1)
            }
            _ => text_result(&std::process::id().to_string()),
        },
        _ => json!({}),
    }
}

/// Not a check: the server that the other tests start. The lines that the test runner prints first
/// stand for the banners that many servers write to their output.
#[test]
fn server() {
    if !set("MCP_TEST") {
        return;
    }
    if let Some(marker) = std::env::var_os("MCP_TEST_FAIL_ONCE")
        && !Path::new(&marker).exists()
    {
        std::fs::write(marker, "").unwrap();
        std::process::exit(1);
    }
    if set("MCP_TEST_LOUD") {
        for line in 0..80 {
            writeln!(stderr(), "line {line} {}", "x".repeat(2000)).unwrap();
        }
    }
    let mut grown = false;
    let mut asking = None;
    for line in stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if request["id"] == "question" {
            let answer = request.get("result").unwrap_or(&request["error"]["code"]);
            let text = answer.to_string();
            send(json!({"jsonrpc": "2.0", "id": asking.take(), "result": text_result(&text)}));
        } else if request["params"]["arguments"]["roots"] == true {
            asking = Some(request["id"].clone());
            send(json!({"jsonrpc": "2.0", "id": "question", "method": "roots/list"}));
        } else if request["params"]["name"] == "ask" {
            asking = Some(request["id"].clone());
            let form = json!({"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]});
            let params = json!({"message": "What is your name?", "requestedSchema": form});
            send(
                json!({"jsonrpc": "2.0", "id": "question", "method": "elicitation/create", "params": params}),
            );
        } else if request.get("id").is_some() {
            let result = answer(&request, &mut grown);
            send(json!({"jsonrpc": "2.0", "id": request["id"], "result": result}));
        }
    }
    std::process::exit(0);
}

fn local(env: Value, more: Value) -> Value {
    let mut variables = object(json!({"MCP_TEST": "1"}));
    variables.extend(object(env));
    let mut config = object(json!({
        "command": std::env::current_exe().unwrap(),
        "args": ["stdio::server", "--exact", "--nocapture", "--test-threads=2"],
        "env": variables, "protocol": "legacy", "timeoutMs": 5000
    }));
    config.extend(object(more));
    config.into()
}

fn one(config: Value) -> fl_mcp::McpServers {
    servers([("local", config)])
}

#[tokio::test]
async fn gives_its_tools_and_runs_them() {
    let dir = temp_dir();
    let runtime = connect(&dir, one(local(json!({}), json!({"protocol": "auto"})))).await;
    let status = state(&runtime);
    assert_eq!(
        (status.state, status.available),
        (Ready, Some(8)),
        "{status:?}"
    );
    assert_eq!(status.protocol.as_deref(), Some("2025-06-18"));
    let diagnostics = status.diagnostics.unwrap();
    assert!(diagnostics[0].contains("\"huge\" has an invalid or oversized inputSchema"));
    let names = ["ask", "crash", "echo", "fail", "grow", "pid", "write"];
    assert_eq!(
        tool_names(&runtime),
        names.map(|name| format!("mcp_local_{name}"))
    );
    assert!(runtime.instructions()[0].text.contains("Use echo"));
    // Nothing of a server runs as harmless, whatever it says.
    assert!(tool(&runtime, "mcp_local_echo").spec().mutating);

    let echo = call(&runtime, "mcp_local_echo", json!({"text": "hello"})).await;
    assert_eq!((echo.ok, echo.output.as_str()), (true, "echo: hello"));
    let wrong = call(&runtime, "mcp_local_echo", json!({})).await;
    assert!(!wrong.ok && wrong.error.unwrap().contains("text"));
    let failed = call(&runtime, "mcp_local_fail", json!({})).await;
    assert!(!failed.ok && failed.error.unwrap().contains("expected failure"));
    // The effect has happened, so an answer that breaks the output schema is no failure.
    let written = call(&runtime, "mcp_local_write", json!({})).await;
    assert!(
        written.ok && written.output.contains("\"accepted\": \"yes\""),
        "{written:?}"
    );
    // No roots are declared, so a server that asks for them learns that.
    let roots = call(&runtime, "mcp_local_ask", json!({"roots": true})).await;
    assert_eq!(roots.output, "-32601", "{roots:?}");
    runtime.close().await;
}

#[tokio::test]
async fn a_crash_ends_the_call_and_the_next_one_starts_the_server_again() {
    let dir = temp_dir();
    let runtime = connect(&dir, one(local(json!({}), json!({"timeoutMs": 60_000})))).await;
    let first = call(&runtime, "mcp_local_pid", json!({})).await;
    let crash = call(&runtime, "mcp_local_crash", json!({}));
    // Long before the limit of the call.
    let crash = tokio::time::timeout(std::time::Duration::from_secs(10), crash)
        .await
        .unwrap();
    assert!(!crash.ok, "{crash:?}");
    until("the loss", || {
        state(&runtime).state != Ready || first.output.is_empty()
    })
    .await;
    let second = call(&runtime, "mcp_local_pid", json!({})).await;
    assert!(second.ok && second.output != first.output, "{second:?}");
    assert_eq!(state(&runtime).state, Ready);
    runtime.close().await;
}

#[tokio::test]
async fn a_server_that_ends_at_its_start_can_be_reconnected() {
    let dir = temp_dir();
    let marker = json!({"MCP_TEST_FAIL_ONCE": dir.join("failed").to_str().unwrap()});
    let runtime = connect(&dir, one(local(marker, json!({})))).await;
    let failed = state(&runtime);
    assert!(matches!(failed.state, Failed | Degraded), "{failed:?}");
    assert_eq!(failed.problem.unwrap().kind, McpProblemKind::Exited);
    assert!(runtime.tools().is_empty());
    let statuses = runtime.reconnect(Some("local")).await.unwrap();
    assert_eq!((statuses[0].state, statuses[0].tools), (Ready, 7));
    assert!(runtime.reconnect(Some("other")).await.is_err());
    runtime.close().await;
}

#[tokio::test]
async fn the_choice_of_tools_and_read_only_hold() {
    let dir = temp_dir();
    let limits = json!({"allowTools": ["echo", "write"], "readOnly": true});
    let runtime = connect(&dir, one(local(json!({}), limits))).await;
    assert_eq!(tool_names(&runtime), ["mcp_local_echo", "mcp_local_write"]);
    let status = state(&runtime);
    assert_eq!((status.tools, status.read_only), (2, Some(true)));
    assert!(
        status
            .diagnostics
            .unwrap()
            .contains(&"allowTools excluded 6 server tools".to_owned())
    );
    let blocked = call(&runtime, "mcp_local_echo", json!({"text": "hello"})).await;
    let error = blocked.error.unwrap();
    assert!(
        !blocked.ok && error.contains("read-only") && error.contains("blocked before execution")
    );
    runtime.close().await;
}

#[tokio::test]
async fn new_tools_appear_after_the_server_says_so() {
    let dir = temp_dir();
    let runtime = connect(&dir, one(local(json!({}), json!({})))).await;
    assert!(call(&runtime, "mcp_local_grow", json!({})).await.ok);
    until("the new tool", || {
        tool_names(&runtime).contains(&"mcp_local_dynamic".to_owned())
    })
    .await;
    assert_eq!((state(&runtime).tools, state(&runtime).state), (8, Ready));
    runtime.close().await;
}

#[tokio::test]
async fn a_question_of_a_server_waits_beside_other_calls() {
    let dir = temp_dir();
    let broker = McpElicitationBroker::new();
    let options = McpSessionOptions {
        elicitation: Some(broker.clone()),
        ..Default::default()
    };
    // The person takes longer than a call may be silent.
    let config = one(local(json!({}), json!({"timeoutMs": 1000})));
    let runtime = Arc::new(connect_mcp_servers(config, &dir, options).await);
    let asking = runtime.clone();
    let asked = tokio::spawn(async move { call(&asking, "mcp_local_ask", json!({})).await });
    until("the question", || broker.pending().len() == 1).await;
    let question = broker.pending().remove(0);
    assert_eq!(
        (question.server.as_str(), question.mode),
        ("local", McpElicitationMode::Form)
    );
    assert_eq!(question.message, "What is your name?");

    tokio::time::sleep(std::time::Duration::from_millis(1300)).await;
    let other = call(&runtime, "mcp_local_echo", json!({"text": "still works"})).await;
    assert!(other.ok, "{other:?}");
    let wrong = json!({"action": "accept", "content": {"name": 5}});
    assert!(broker.answer(&question.id, wrong).is_err());
    let right = json!({"action": "accept", "content": {"name": "Sasha"}});
    assert!(broker.answer(&question.id, right).unwrap());
    let answered = asked.await.unwrap();
    assert!(
        answered.ok && answered.output.contains("Sasha"),
        "{answered:?}"
    );
    runtime.close().await;
}

#[tokio::test]
async fn a_new_list_keeps_the_process_of_an_unchanged_server() {
    let dir = temp_dir();
    let plain = || local(json!({}), json!({}));
    let runtime = connect(&dir, servers([("kept", plain()), ("changed", plain())])).await;
    let pid = async |server: &str| {
        call(&runtime, &format!("mcp_{server}_pid"), json!({}))
            .await
            .output
    };
    let before = (pid("kept").await, pid("changed").await);
    let changed = local(json!({"CHANGED": "yes"}), json!({}));
    runtime
        .apply(servers([("kept", plain()), ("changed", changed)]), true)
        .await;
    assert_eq!(pid("kept").await, before.0);
    assert_ne!(pid("changed").await, before.1);
    let off = local(
        json!({}),
        json!({"allowTools": ["pid"], "offTools": ["pid"]}),
    );
    runtime.apply(servers([("kept", off)]), true).await;
    assert!(runtime.tools().is_empty());
    assert_eq!(state(&runtime).id, "kept");
    runtime.close().await;
}

#[tokio::test]
async fn logs_are_bounded() {
    let dir = temp_dir();
    let runtime = connect(&dir, one(local(json!({"MCP_TEST_LOUD": "1"}), json!({})))).await;
    let logs = runtime.logs(100);
    assert!((1..=50).contains(&logs.len()));
    assert!(
        logs.iter()
            .all(|line| line.server == "local" && line.message.chars().count() <= 1000)
    );
    assert!(state(&runtime).logs.unwrap().len() <= 10);
    assert!(runtime.logs(0).is_empty());
    runtime.close().await;
}

#[tokio::test]
async fn a_broken_server_leaves_the_others_alone() {
    let dir = temp_dir();
    let entries = servers([
        ("good", local(json!({}), json!({}))),
        ("absent", json!({"command": "flecten-no-such-program"})),
        ("wrong", json!({"url": "file:///tmp/socket"})),
        (
            "off",
            json!({"command": "flecten-no-such-program", "enabled": false}),
        ),
    ]);
    let runtime = connect(&dir, entries).await;
    let statuses = runtime.statuses();
    assert_eq!(
        statuses
            .iter()
            .map(|status| status.state)
            .collect::<Vec<_>>(),
        [Ready, Failed, Failed]
    );
    let absent = statuses[1].problem.as_ref().unwrap();
    assert_eq!(absent.kind, McpProblemKind::RuntimeMissing);
    assert_eq!(absent.command.as_deref(), Some("flecten-no-such-program"));
    assert_eq!(
        statuses[2].problem.as_ref().unwrap().kind,
        McpProblemKind::InvalidConfig
    );
    assert_eq!(runtime.tools().len(), 7);
    runtime.close().await;
}
