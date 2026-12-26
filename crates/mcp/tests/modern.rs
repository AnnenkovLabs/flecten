//! Servers of the 2026 protocol: no session, questions inside answers, changes by subscription.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use fl_events::mcp_status::McpServerState::Ready;
use fl_mcp::{McpElicitationBroker, McpSessionOptions, connect_mcp_servers};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::sync::mpsc::{self, UnboundedSender};

use crate::support::{
    Got, Server, call, connect, event, plain_tool, servers, state, status, tool_names, until,
};

const VERSION: &str = "2026-07-28";

fn complete(got: &Got, more: Value) -> Response {
    let mut result = json!({"resultType": "complete", "ttlMs": 0, "cacheScope": "private"});
    result
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    got.reply(result)
}

fn answer(
    got: &Got,
    grown: &AtomicBool,
    changes: &Mutex<Option<UnboundedSender<String>>>,
) -> Response {
    let message = got.message();
    let params = &message["params"];
    match got.method().as_str() {
        "server/discover" => complete(
            got,
            json!({
                "supportedVersions": [VERSION], "instructions": "Ask for a date.",
                "capabilities": {"tools": {"listChanged": true}},
                "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "modern", "version": "2"}}
            }),
        ),
        "subscriptions/listen" => {
            let (sender, receiver) = mpsc::unbounded_channel::<String>();
            let id = message["id"].to_string();
            let subscription = json!({"io.modelcontextprotocol/subscriptionId": id});
            let wanted = &params["notifications"];
            let accepted = json!({
                "jsonrpc": "2.0", "method": "notifications/subscriptions/acknowledged",
                "params": {"notifications": wanted, "_meta": subscription}
            });
            sender.send(event(&accepted)).unwrap();
            *changes.lock().unwrap() = Some(sender);
            let sent = futures_util::stream::unfold(receiver, async |mut receiver| {
                Some((receiver.recv().await?, receiver))
            });
            let body = Body::from_stream(sent.map(Ok::<_, std::io::Error>));
            ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
        }
        "tools/list" => {
            let mut tools = vec![plain_tool("book")];
            if grown.load(Ordering::Relaxed) {
                tools.push(plain_tool("cancel"));
            }
            complete(got, json!({"tools": tools}))
        }
        "tools/call" => {
            let day = &params["inputResponses"]["day"];
            if day.is_null() {
                let form = json!({"type": "object", "properties": {"day": {"type": "string"}}, "required": ["day"]});
                let ask = json!({"method": "elicitation/create", "params": {
                    "mode": "form", "message": "Which day?", "requestedSchema": form
                }});
                return got.reply(json!({
                    "resultType": "input_required", "inputRequests": {"day": ask}, "requestState": "step-2"
                }));
            }
            assert_eq!(params["requestState"], "step-2");
            let text = format!("booked {}", day["content"]["day"].as_str().unwrap());
            complete(got, json!({"content": [{"type": "text", "text": text}]}))
        }
        other => panic!("unexpected {other}"),
    }
}

#[tokio::test]
async fn asks_the_person_inside_a_call_and_follows_changes() {
    let (grown, changes) = (AtomicBool::new(false), Mutex::new(None));
    let shared = std::sync::Arc::new((grown, changes));
    let server_state = shared.clone();
    let server = Server::new(move |got| Some(answer(got, &server_state.0, &server_state.1))).await;
    let broker = McpElicitationBroker::new();
    let options = McpSessionOptions {
        elicitation: Some(broker.clone()),
        ..Default::default()
    };
    let entries = servers([("remote", json!({"url": server.url()}))]);
    let runtime = connect_mcp_servers(entries, Path::new("."), options).await;
    let ready = state(&runtime);
    assert_eq!(
        (ready.state, ready.protocol.as_deref()),
        (Ready, Some(VERSION)),
        "{ready:?}"
    );
    assert!(runtime.instructions()[0].text.contains("Ask for a date."));

    let asking = runtime.clone();
    let asked = tokio::spawn(async move { call(&asking, "mcp_remote_book", json!({})).await });
    until("the question", || !broker.pending().is_empty()).await;
    let question = broker.pending().remove(0);
    assert_eq!(question.message, "Which day?");
    assert!(
        broker
            .answer(
                &question.id,
                json!({"action": "accept", "content": {"day": "Friday"}})
            )
            .unwrap()
    );
    let booked = asked.await.unwrap();
    assert_eq!(
        (booked.ok, booked.output.as_str()),
        (true, "booked Friday"),
        "{booked:?}"
    );

    until("the subscription", || shared.1.lock().unwrap().is_some()).await;
    shared.0.store(true, Ordering::Relaxed);
    let id = server
        .got()
        .iter()
        .find(|got| got.method() == "subscriptions/listen")
        .unwrap()
        .message()["id"]
        .to_string();
    let changed = json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed", "params": {
        "_meta": {"io.modelcontextprotocol/subscriptionId": id}
    }});
    shared
        .1
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .send(event(&changed))
        .unwrap();
    until("the new tool", || tool_names(&runtime).len() == 2).await;
    assert!(!server.got().iter().any(|got| got.method() == "initialize"));
    tokio::time::timeout(Duration::from_secs(5), runtime.close())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_chosen_version_that_the_server_lacks_is_an_error() {
    let server = Server::new(|_| None).await;
    let entries = servers([(
        "remote",
        json!({"url": server.url(), "protocolVersion": VERSION}),
    )]);
    let runtime = connect(Path::new("."), entries).await;
    let refused = state(&runtime);
    assert_ne!(refused.state, Ready, "{refused:?}");
    assert!(refused.error.is_some());
    assert!(!server.got().iter().any(|got| got.method() == "initialize"));
    runtime.close().await;
}

/// The library waits ten seconds for `server/discover`, then tries `initialize`.
#[tokio::test]
async fn a_slow_server_without_initialize_is_still_connected() {
    let server = Server::start(async |got: Got| match got.method().as_str() {
        "initialize" => Some(status(400)),
        "server/discover" => {
            tokio::time::sleep(Duration::from_millis(10_300)).await;
            Some(answer(&got, &AtomicBool::new(false), &Mutex::new(None)))
        }
        _ => Some(answer(&got, &AtomicBool::new(false), &Mutex::new(None))),
    })
    .await;
    let runtime = connect(
        Path::new("."),
        servers([("remote", json!({"url": server.url()}))]),
    )
    .await;
    let ready = state(&runtime);
    assert_eq!(
        (ready.state, ready.protocol.as_deref()),
        (Ready, Some(VERSION)),
        "{ready:?}"
    );
}
