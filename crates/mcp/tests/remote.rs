//! Remote servers: Streamable HTTP, the older SSE, and what goes wrong with them.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, header};
use axum::response::IntoResponse;
use fl_events::mcp_status::McpServerState::{Degraded, Failed, Ready};
use fl_mcp::{McpContextKind, McpServers};
use fl_proto::mcp::McpProblemKind;
use futures_util::StreamExt;
use serde_json::json;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::support::{
    Server, call, connect, connect_to, event, events, initialized, json_response, object,
    plain_tool, servers, state, status, text_result, tool_names, until,
};

fn with(url: String, more: serde_json::Value) -> McpServers {
    let mut config = object(json!({"url": url}));
    config.extend(object(more));
    servers([("remote", config.into())])
}

#[tokio::test]
async fn gives_tools_resources_and_prompts_and_follows_changes() {
    let grown = AtomicBool::new(false);
    let server = Server::new(move |got| {
        let params = &got.message()["params"];
        Some(match got.method().as_str() {
            "initialize" => {
                let able = json!({"tools": {}, "resources": {"listChanged": true}, "prompts": {}});
                let mut result = initialized(able, json!({"name": "fake", "version": "1.0.0"}));
                result["instructions"] = "Use echo remotely.".into();
                let mut response = got.reply(result);
                response.headers_mut().insert("mcp-session-id", "session-1".parse().unwrap());
                response
            }
            "tools/list" => got.reply(json!({"tools": [{
                "name": "echo", "title": "Echo", "description": "Return the supplied text",
                "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}
            }]})),
            "tools/call" => got.reply(json!({
                "content": [{"type": "text", "text": format!("echo: {}", params["arguments"]["text"].as_str()?)}],
                "structuredContent": {"length": 2}, "isError": false
            })),
            "resources/list" => {
                let mut list = vec![json!({"uri": "file:///a", "name": "A", "description": "Alpha"})];
                if grown.load(Ordering::Relaxed) {
                    list.push(json!({"uri": "file:///b", "name": "B"}));
                }
                got.reply(json!({"resources": list}))
            }
            "resources/templates/list" => got.reply(json!({"resourceTemplates": []})),
            "resources/read" => {
                let uri = &params["uri"];
                let result = json!({"contents": [{"uri": uri, "mimeType": "text/plain", "text": "hello"}]});
                if uri != "file:///notify" {
                    return Some(got.reply(result));
                }
                grown.store(true, Ordering::Relaxed);
                let answer = json!({"jsonrpc": "2.0", "id": got.message()["id"], "result": result});
                let changed = json!({"jsonrpc": "2.0", "method": "notifications/resources/list_changed"});
                events(vec![(Duration::ZERO, event(&changed)), (Duration::ZERO, event(&answer))])
            }
            // The second page has the prompt.
            "prompts/list" if params["cursor"].is_null() => {
                got.reply(json!({"prompts": [], "nextCursor": "2"}))
            }
            "prompts/list" => got.reply(json!({"prompts": [{
                "name": "greet", "description": "Greeting prompt", "arguments": [{"name": "name", "required": true}]
            }]})),
            "prompts/get" => {
                let text = format!("Hello {}", params["arguments"]["name"].as_str()?);
                got.reply(json!({"messages": [{"role": "user", "content": {"type": "text", "text": text}}]}))
            }
            _ => return None,
        })
    })
    .await;
    let runtime = connect(
        Path::new("."),
        with(server.url(), json!({"headers": {"x-team": "blue"}})),
    )
    .await;

    let status = state(&runtime);
    assert_eq!(
        (status.state, status.tools, status.available),
        (Ready, 3, Some(1))
    );
    assert_eq!((status.resources, status.prompts), (Some(1), Some(1)));
    assert_eq!(status.protocol.as_deref(), Some("2025-06-18"));
    let names = [
        "mcp_remote_echo",
        "mcp_remote_read_resource",
        "mcp_remote_use_prompt",
    ];
    assert_eq!(tool_names(&runtime), names);
    let guidance = &runtime.instructions()[0].text;
    for part in ["Use echo remotely.", "# MCP catalogs", "file:///a", "greet"] {
        assert!(guidance.contains(part), "{part} in {guidance}");
    }

    let echoed = call(&runtime, "mcp_remote_echo", json!({"text": "hi"})).await;
    assert!(
        echoed.ok && echoed.output.contains("echo: hi"),
        "{echoed:?}"
    );
    let read = call(
        &runtime,
        "mcp_remote_read_resource",
        json!({"uri": "file:///a"}),
    )
    .await;
    assert!(read.ok && read.output.contains("hello"), "{read:?}");
    let attached = runtime
        .attach_resource("remote", "file:///a")
        .await
        .unwrap();
    assert_eq!(attached.kind, McpContextKind::Resource);
    assert!(attached.text.contains("hello") && attached.text.contains("file:///a"));
    let prompt = runtime
        .invoke_prompt("remote", "greet", object(json!({"name": "Sasha"})))
        .await
        .unwrap();
    assert!(prompt.text.contains("Hello Sasha"), "{}", prompt.text);
    assert!(runtime.attach_resource("other", "file:///a").await.is_err());

    let last = server.got().pop().unwrap();
    assert_eq!(last.header("mcp-session-id"), Some("session-1"));
    assert_eq!(last.header("mcp-protocol-version"), Some("2025-06-18"));
    assert_eq!(last.header("x-team"), Some("blue"));

    runtime
        .attach_resource("remote", "file:///notify")
        .await
        .unwrap();
    until("the new resource", || state(&runtime).resources == Some(2)).await;
    let listed = &runtime.catalogs()[0].resources;
    assert_eq!(
        listed
            .iter()
            .map(|entry| entry.uri.as_str())
            .collect::<Vec<_>>(),
        ["file:///a", "file:///b"]
    );
    runtime.close().await;
    assert!(runtime.statuses().is_empty());
}

#[tokio::test]
async fn names_for_the_model_stay_apart_and_never_change() {
    let server = Server::new(|got| {
        let tools = ["a.b", "a_b", &"n".repeat(70)].map(plain_tool);
        (got.method() == "tools/list").then(|| got.reply(json!({"tools": tools})))
    })
    .await;
    let runtime = connect_to(&server).await;
    // Chats and permission rules hold these names.
    let long = format!("mcp_remote_{}_0jcfyrj", "n".repeat(45));
    assert_eq!(
        tool_names(&runtime),
        ["mcp_remote_a_b", "mcp_remote_a_b_16bgdqb", &long]
    );
    let called = call(&runtime, "mcp_remote_a_b_16bgdqb", json!({})).await;
    assert!(!called.ok);
    let sent = server.got().pop().unwrap().message();
    assert_eq!(sent["params"]["name"], "a.b");
    runtime.close().await;
}

/// A server that knows a newer request but answers it in its own way, and one that refuses it.
#[tokio::test]
async fn a_probe_that_fails_leads_to_the_older_handshake() {
    let server = Server::new(|got| match (got.path.as_str(), got.method().as_str()) {
        ("/refuses", "server/discover") => Some(status(400)),
        ("/empty", "server/discover") => Some(got.reply(json!({}))),
        ("/strict", "server/discover") => {
            let error = json!({"code": -32020, "message": "Header mismatch"});
            Some(json_response(
                200,
                &json!({"jsonrpc": "2.0", "id": got.message()["id"], "error": error}),
            ))
        }
        ("/older", "server/discover") => Some(got.reply(json!({
            "resultType": "complete", "supportedVersions": ["2025-06-18"], "capabilities": {},
            "ttlMs": 0, "cacheScope": "private"
        }))),
        (_, "tools/list") => Some(got.reply(json!({"tools": [plain_tool("echo")]}))),
        _ => None,
    })
    .await;
    let address = |path: &str| json!({"url": format!("{}/{path}", server.base)});
    let entries = servers(
        ["refuses", "empty", "strict", "older", "unknown"].map(|path| (path, address(path))),
    );
    let runtime = connect(Path::new("."), entries).await;
    for status in runtime.statuses() {
        assert_eq!((status.state, status.tools), (Ready, 1), "{status:?}");
        assert_eq!(status.protocol.as_deref(), Some("2025-06-18"));
    }
    runtime.close().await;
}

#[tokio::test]
async fn a_server_that_warms_up_is_tried_again() {
    let attempts = AtomicUsize::new(0);
    let server = Server::new(move |got| match got.method().as_str() {
        "initialize" if attempts.fetch_add(1, Ordering::Relaxed) == 0 => Some(status(503)),
        "tools/list" => Some(got.reply(json!({"tools": [plain_tool("echo")]}))),
        _ => None,
    })
    .await;
    let runtime = connect(
        Path::new("."),
        with(server.url(), json!({"protocolVersion": "legacy"})),
    )
    .await;
    let degraded = state(&runtime);
    assert_eq!((degraded.state, degraded.tools), (Degraded, 0));
    assert!(degraded.next_retry_at.is_some() && degraded.error.is_some());
    assert_eq!(degraded.last_error, degraded.error);

    until("ready", || state(&runtime).state == Ready).await;
    let ready = state(&runtime);
    assert_eq!(
        (ready.error, ready.last_error, ready.next_retry_at),
        (None, None, None)
    );
    assert_eq!(tool_names(&runtime), ["mcp_remote_echo"]);
    runtime.close().await;
}

#[tokio::test]
async fn an_address_without_a_server_is_told_in_the_same_words_on_every_computer() {
    let gone = Server::new(|_| None).await.url();
    let runtime = connect(Path::new("."), with(gone, json!({}))).await;
    let now = state(&runtime);
    let words = "Version negotiation probe failed: Unable to connect. Is the computer able to access the url?";
    assert_eq!(now.error.as_deref(), Some(words));
    assert_eq!(
        now.problem.map(|problem| problem.kind),
        Some(McpProblemKind::Unreachable)
    );
    runtime.close().await;
}

#[tokio::test]
async fn a_forgotten_session_is_opened_anew_by_the_next_call() {
    let (sessions, forgets) = (AtomicUsize::new(0), AtomicBool::new(true));
    let server = Server::new(move |got| match got.method().as_str() {
        "initialize" => {
            let session = sessions.fetch_add(1, Ordering::Relaxed) + 1;
            let mut response = got.reply(initialized(
                json!({"tools": {}}),
                json!({"name": "a", "version": "1"}),
            ));
            response
                .headers_mut()
                .insert("mcp-session-id", format!("s-{session}").parse().unwrap());
            Some(response)
        }
        "tools/list" => Some(got.reply(json!({"tools": [plain_tool("echo")]}))),
        "tools/call" if forgets.swap(false, Ordering::Relaxed) => Some(status(404)),
        "tools/call" => Some(got.reply(text_result(got.header("mcp-session-id")?))),
        _ => None,
    })
    .await;
    let runtime = connect_to(&server).await;
    let lost = call(&runtime, "mcp_remote_echo", json!({})).await;
    assert!(!lost.ok, "{lost:?}");
    let found = call(&runtime, "mcp_remote_echo", json!({})).await;
    assert!(
        found.ok && found.output.starts_with("s-") && found.output != "s-1",
        "{found:?}"
    );
    assert_eq!(state(&runtime).state, Ready);
    runtime.close().await;
}

#[tokio::test]
async fn progress_keeps_a_call_alive_and_silence_ends_it() {
    let server = Server::start(async |got| match got.method().as_str() {
        "tools/list" => Some(got.reply(json!({"tools": [plain_tool("slow"), plain_tool("silent")]}))),
        "tools/call" if got.message()["params"]["name"] == "silent" => {
            tokio::time::sleep(Duration::from_secs(3)).await;
            None
        }
        "tools/call" => {
            let message = got.message();
            let token = &message["params"]["_meta"]["progressToken"];
            assert!(!token.is_null());
            let mut sent: Vec<_> = (1..=4)
                .map(|step| {
                    let params = json!({"progressToken": token, "progress": step, "total": 4});
                    let note = json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": params});
                    (Duration::from_millis(400), event(&note))
                })
                .collect();
            let done = json!({"jsonrpc": "2.0", "id": message["id"], "result": text_result("done")});
            sent.push((Duration::ZERO, event(&done)));
            Some(events(sent))
        }
        _ => None,
    })
    .await;
    let runtime = connect(
        Path::new("."),
        with(server.url(), json!({"timeoutMs": 1000})),
    )
    .await;
    // About 1.6 seconds in total, more than the limit that every note starts anew.
    let slow = call(&runtime, "mcp_remote_slow", json!({})).await;
    assert_eq!((slow.ok, slow.output.as_str()), (true, "done"), "{slow:?}");
    let silent = call(&runtime, "mcp_remote_silent", json!({})).await;
    assert!(!silent.ok && silent.error.unwrap().contains("timed out"));
    runtime.close().await;
}

#[tokio::test]
async fn a_server_from_before_streamable_http_speaks_sse() {
    let (sender, receiver) = mpsc::unbounded_channel::<String>();
    let receiver = Mutex::new(Some(receiver));
    let server = Server::new(move |got| {
        if got.verb == Method::GET && got.path == "/mcp" {
            let receiver = receiver.lock().unwrap().take()?;
            let _ = sender.send("event: endpoint\ndata: /messages\n\n".to_owned());
            let sent = futures_util::stream::unfold(receiver, async |mut receiver| {
                Some((receiver.recv().await?, receiver))
            });
            let body = Body::from_stream(sent.map(Ok::<_, std::io::Error>));
            return Some(([(header::CONTENT_TYPE, "text/event-stream")], body).into_response());
        }
        if got.path != "/messages" {
            return Some(status(405));
        }
        let message = got.message();
        if message.get("id").is_some() {
            let result = if got.method() == "initialize" {
                json!({
                    "protocolVersion": "2024-11-05", "capabilities": {"tools": {}},
                    "serverInfo": {"name": "old", "version": "1.0.0"}
                })
            } else {
                json!({"tools": [plain_tool("ping")]})
            };
            let _ = sender.send(event(
                &json!({"jsonrpc": "2.0", "id": message["id"], "result": result}),
            ));
        }
        Some(status(202))
    })
    .await;
    let runtime = connect_to(&server).await;
    let old = state(&runtime);
    assert_eq!(
        (old.state, old.protocol.as_deref()),
        (Ready, Some("2024-11-05")),
        "{old:?}"
    );
    assert_eq!(tool_names(&runtime), ["mcp_remote_ping"]);
    let versions = server
        .got()
        .into_iter()
        .filter(|got| got.path == "/messages");
    let versions: Vec<_> = versions
        .map(|got| got.header("mcp-protocol-version").map(str::to_owned))
        .collect();
    assert_eq!(versions[0], None);
    assert!(
        versions[1..]
            .iter()
            .all(|version| version.as_deref() == Some("2024-11-05"))
    );
    runtime.close().await;
}

#[tokio::test]
async fn headers_never_follow_a_redirect_to_another_address() {
    let other = Server::new(|_| Some(status(202))).await;
    let target = other.url();
    let server = Server::new(move |_| {
        Some(
            (
                axum::http::StatusCode::TEMPORARY_REDIRECT,
                [(header::LOCATION, target.clone())],
            )
                .into_response(),
        )
    })
    .await;
    let config = with(
        server.url(),
        json!({"headers": {"x-custom-secret": "fixture-only-key"}}),
    );
    let runtime = connect(Path::new("."), config).await;
    let refused = state(&runtime);
    assert_ne!(refused.state, Ready);
    assert!(refused.error.unwrap().contains("redirect"));
    assert!(other.got().is_empty());
    runtime.close().await;
}

#[tokio::test]
async fn a_refusal_is_told_by_what_was_sent() {
    let server =
        Server::new(|got| Some(status(if got.path == "/locked" { 401 } else { 400 }))).await;
    let address = |path: &str| format!("{}{path}", server.base);
    let key = json!({"Authorization": "token"});
    let runtime = connect(
        Path::new("."),
        servers([
            ("key", json!({"url": address("/mcp"), "headers": key})),
            ("open", json!({"url": address("/mcp")})),
            ("locked", json!({"url": address("/locked")})),
            (
                "locked key",
                json!({"url": address("/locked"), "headers": key}),
            ),
        ]),
    )
    .await;
    let problems = [
        McpProblemKind::KeyRejected,
        McpProblemKind::NotMcp,
        McpProblemKind::SignIn,
        McpProblemKind::KeyRejected,
    ];
    for (status, kind) in runtime.statuses().iter().zip(problems) {
        let problem = status.problem.as_ref().unwrap();
        assert_eq!((status.state, problem.kind), (Failed, kind), "{status:?}");
        assert_eq!(status.next_retry_at, None);
    }
    runtime.close().await;
}

#[tokio::test]
async fn a_server_that_nobody_waits_for_appears_by_itself() {
    let gate = CancellationToken::new();
    let opened = gate.clone();
    let server = Server::start(move |got| {
        let opened = opened.clone();
        async move {
            opened.cancelled().await;
            (got.method() == "tools/list")
                .then(|| got.reply(json!({"tools": [plain_tool("echo")]})))
        }
    })
    .await;
    let changes = Arc::new(AtomicUsize::new(0));
    let counted = changes.clone();
    let options = fl_mcp::McpSessionOptions {
        wait: false,
        on_change: Some(Arc::new(move || {
            counted.fetch_add(1, Ordering::Relaxed);
        })),
        ..Default::default()
    };
    let config = with(server.url(), json!({}));
    let runtime = fl_mcp::connect_mcp_servers(config.clone(), Path::new("."), options).await;
    assert!(runtime.tools().is_empty());
    gate.cancel();
    runtime.settled().await;
    assert_eq!(tool_names(&runtime), ["mcp_remote_echo"]);
    assert!(changes.load(Ordering::Relaxed) > 0);

    // The same settings keep the connection, a choice of tools does not end it either.
    let before = server.got().len();
    runtime.apply(config, true).await;
    runtime
        .apply(with(server.url(), json!({"offTools": ["echo"]})), true)
        .await;
    assert!(runtime.tools().is_empty());
    assert_eq!(server.got().len(), before);
    runtime.close().await;
}
