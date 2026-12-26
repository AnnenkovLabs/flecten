//! Tool servers of the settings, as the window adds, limits and removes them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

use crate::http::{Answer, Request, Service, json as answer, serve};
use crate::provider::serve as model;
use crate::support::{Home, Sidecar};

const PAGE: &str = "<!doctype html><p>board</p>";

/// A tool server over HTTP.
fn reply(request: &Request) -> Answer {
    if !request.line.starts_with("POST ") {
        return Some((405, "text/plain", String::new()));
    }
    let message: Value = serde_json::from_str(&request.body).unwrap();
    let Some(id) = message.get("id") else {
        return Some((202, "text/plain", String::new()));
    };
    let schema = json!({ "type": "object", "properties": {} });
    let tool = |name: &str, ui: Value| json!({ "name": name, "description": name, "inputSchema": schema, "_meta": { "ui": ui } });
    let result = match message["method"].as_str().unwrap() {
        "initialize" => json!({ "protocolVersion": message["params"]["protocolVersion"],
            "capabilities": { "tools": {}, "resources": {} },
            "serverInfo": { "name": "Board", "version": "1.0.0" } }),
        "tools/list" => json!({ "tools": [
            tool("show", json!({ "resourceUri": "ui://board/a" })),
            tool("refresh", json!({ "visibility": ["app"] })),
            tool("think", json!({ "visibility": ["model"] })),
        ] }),
        "tools/call" => json!({ "content": [{ "type": "text", "text": "fresh" }] }),
        "resources/list" => json!({ "resources": [] }),
        "resources/read" => json!({ "contents": [{
            "uri": "ui://board/a", "mimeType": "text/html ; charset=utf-8; profile=mcp-app",
            "blob": base64::engine::general_purpose::STANDARD.encode(PAGE),
            "_meta": { "ui": { "prefersBorder": true } },
        }] }),
        _ => {
            let error = json!({ "code": -32601, "message": "Method not found" });
            return answer(&json!({ "jsonrpc": "2.0", "id": id, "error": error }));
        }
    };
    answer(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// A trusted project, and one server when it is there from the beginning.
async fn start(service: &Service, saved: bool) -> (Home, Sidecar) {
    let home = Home::with(&model(Vec::new()).await, |config| {
        if saved {
            config["mcp"] =
                json!({ "servers": { "board": { "url": format!("{}/mcp", service.origin) } } });
        }
    });
    let mut sidecar = home.start();
    sidecar.get(json!({ "type": "trust.accept" })).await;
    (home, sidecar)
}

async fn settled(sidecar: &mut Sidecar) -> Value {
    loop {
        let server =
            sidecar.get(json!({ "type": "mcp.status" })).await["mcp"]["servers"][0].clone();
        if !server.is_null() && server["state"] != "connecting" {
            return server;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn offered(sidecar: &mut Sidecar) -> u64 {
    let status = sidecar
        .get(json!({ "type": "status", "sessionId": "c1" }))
        .await;
    status["info"]["mcp"]["tools"].as_u64().unwrap()
}

/// Everything that is written about the settings: the file and the secrets beside it.
fn file(home: &Home) -> (Value, String) {
    let read = |path| std::fs::read_to_string(path).unwrap_or_default();
    let secrets = [
        home.dir.join("secrets.json"),
        home.project.join(".flecten/secrets.json"),
    ];
    let config = serde_json::from_str(&read(home.dir.join("config.json"))).unwrap();
    (config, secrets.map(read).concat())
}

#[tokio::test]
async fn a_server_comes_and_goes_with_its_key_and_its_rules() {
    const KEY: &str = "key-that-stays-secret";
    let service = serve(reply).await;
    let (home, mut sidecar) = start(&service, false).await;
    let draft = json!({ "id": "fx", "name": "Fixture",
        "server": { "kind": "remote", "url": format!("{}/mcp", service.origin),
            "headers": { "X-Api-Key": "${token}" } },
        "fields": [{ "key": "token", "label": "Token", "required": true, "secret": true }] });
    let add = json!({ "type": "mcp.add", "draft": draft, "values": { "token": KEY } });
    assert_eq!(sidecar.get(add).await["id"], "fx");
    let server = settled(&mut sidecar).await;
    assert_eq!(
        (&server["state"], &server["name"]),
        (&json!("ready"), &json!("Fixture")),
        "{server}"
    );
    assert_eq!(service.seen().last().unwrap().header("x-api-key"), KEY);
    let (config, secrets) = file(&home);
    assert!(!config.to_string().contains(KEY) && secrets.contains(KEY));
    let detail = sidecar
        .get(json!({ "type": "mcp.detail", "id": "fx" }))
        .await;
    assert_eq!(detail["mcpDetail"]["values"], json!(["X-Api-Key"]));
    assert!(!detail.to_string().contains(KEY));

    let count = offered(&mut sidecar).await;
    let access = |tool: &str, access: &str| json!({ "type": "mcp.access", "id": "fx", "tools": [tool], "access": access });
    sidecar.get(access("think", "off")).await;
    assert_eq!(offered(&mut sidecar).await, count - 1);
    let asked = sidecar.get(access("show", "ask")).await;
    let tools = asked["mcp"]["servers"][0]["tools"].as_array().unwrap();
    assert!(
        tools
            .iter()
            .any(|tool| tool["name"] == "show" && tool["access"] == "ask"),
        "{asked}"
    );
    let rule = json!({ "action": "mcp", "tool": "mcp_fx_show", "policy": "ask" });
    let rules = file(&home).0["permissions"]["rules"].clone();
    assert!(rules.as_array().unwrap().contains(&rule), "{rules}");

    sidecar
        .get(json!({ "type": "mcp.remove", "id": "fx" }))
        .await;
    let (config, secrets) = file(&home);
    let left = |value: &Value| value.as_array().map_or(0, Vec::len);
    assert_eq!(left(&config["permissions"]["rules"]), 0);
    assert!(config["mcp"]["servers"].get("fx").is_none() && !secrets.contains(KEY));
    sidecar.end().await;
}

#[tokio::test]
async fn a_widget_opens_calls_its_own_tool_and_stays_readable_while_the_server_is_off() {
    let service = serve(reply).await;
    let (home, mut sidecar) = start(&service, true).await;
    assert_eq!(settled(&mut sidecar).await["state"], "ready");
    let open = json!({ "type": "mcp.app.open", "server": "board", "uri": "ui://board/a" });
    let page = |saved: bool| json!({ "html": PAGE, "prefersBorder": true, "saved": saved });
    assert_eq!(sidecar.get(open.clone()).await["mcpApp"], page(false));
    let call =
        |tool: &str| json!({ "type": "mcp.app.call", "server": "board", "tool": tool, "args": {} });
    let fresh = sidecar.get(call("refresh")).await;
    assert_eq!(
        fresh["mcpResult"]["content"],
        json!([{ "type": "text", "text": "fresh" }])
    );
    let refused = async |sidecar: &mut Sidecar, tool: &str, reason: &str| {
        let answer = sidecar.ask(call(tool)).await;
        assert!(
            answer["error"].as_str().unwrap().contains(reason),
            "{answer}"
        );
    };
    refused(&mut sidecar, "think", "cannot call").await;
    let off = json!({ "type": "mcp.access", "id": "board", "tools": ["refresh"], "access": "off" });
    sidecar.get(off).await;
    refused(&mut sidecar, "refresh", "turned off").await;

    const SECRET: &str = "client-secret-value";
    let edit = |edit: Value| json!({ "type": "mcp.edit", "id": "board", "edit": edit });
    sidecar
        .get(edit(json!({ "clientId": "app", "clientSecret": SECRET })))
        .await;
    let (config, secrets) = file(&home);
    assert!(!config.to_string().contains(SECRET) && secrets.contains(SECRET));
    let detail = sidecar
        .get(json!({ "type": "mcp.detail", "id": "board" }))
        .await["mcpDetail"]
        .clone();
    assert_eq!(
        json!([
            detail["clientId"],
            detail["clientSecret"],
            detail["redirect"]
        ]),
        json!(["app", true, "http://127.0.0.1:47823/oauth/callback"])
    );
    sidecar.get(edit(json!({ "enabled": false }))).await;
    assert_eq!(sidecar.get(open).await["mcpApp"], page(true));
    sidecar
        .get(json!({ "type": "mcp.remove", "id": "board" }))
        .await;
    let copies = std::fs::read_dir(home.project.join(".flecten/mcp-apps")).unwrap();
    assert_eq!(copies.count(), 0);
    sidecar.end().await;
}

// The service holds a thread while it is silent.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_window_does_not_wait_for_a_slow_server() {
    let ready = Arc::new(AtomicBool::new(false));
    let answers = ready.clone();
    let service = serve(move |request| {
        for _ in 0..2000 {
            if answers.load(Ordering::SeqCst) {
                break;
            }
            tokio::task::block_in_place(|| sleep(Duration::from_millis(5)));
        }
        reply(request)
    })
    .await;
    let (_home, mut sidecar) = start(&service, true).await;
    assert_eq!(offered(&mut sidecar).await, 0);
    ready.store(true, Ordering::SeqCst);
    settled(&mut sidecar).await;
    assert!(offered(&mut sidecar).await > 0);
    sidecar.end().await;
}
