//! Servers for the tests.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use fl_base::BoxFuture;
use fl_base::json::JsonObject;
use fl_events::ToolResult;
use fl_events::mcp_status::McpServerStatus;
use fl_mcp::{McpServers, McpSessionOptions, McpSessionRuntime, connect_mcp_servers};
use fl_ports::Tool;
use fl_ports::testing::tool_context;
use futures_util::stream;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// A request as a server of the tests got it.
#[derive(Clone)]
pub struct Got {
    pub verb: Method,
    pub path: String,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Got {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn message(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_default()
    }

    /// The method of the MCP message.
    pub fn method(&self) -> String {
        self.message()["method"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    /// The answer `result` to the MCP message.
    pub fn reply(&self, result: Value) -> Response {
        json_response(
            200,
            &json!({"jsonrpc": "2.0", "id": self.message()["id"], "result": result}),
        )
    }
}

pub fn json_response(status: u16, body: &Value) -> Response {
    let kind = [(header::CONTENT_TYPE, "application/json")];
    (status_code(status), kind, body.to_string()).into_response()
}

fn status_code(status: u16) -> StatusCode {
    StatusCode::from_u16(status).unwrap()
}

pub fn status(status: u16) -> Response {
    status_code(status).into_response()
}

/// A stream of events: each one after its pause.
pub fn events(events: Vec<(Duration, String)>) -> Response {
    let body = stream::unfold(events.into_iter(), async |mut events| {
        let (pause, event) = events.next()?;
        tokio::time::sleep(pause).await;
        Some((Ok::<_, std::io::Error>(event), events))
    });
    let kind = [(header::CONTENT_TYPE, "text/event-stream")];
    (kind, Body::from_stream(body)).into_response()
}

pub fn event(message: &Value) -> String {
    format!("event: message\ndata: {message}\n\n")
}

type Answer = Arc<dyn Fn(Got) -> BoxFuture<'static, Option<Response>> + Send + Sync>;

/// An HTTP server on a free port. It ends when it is dropped.
pub struct Server {
    /// The address without a slash at its end.
    pub base: String,
    got: Arc<Mutex<Vec<Got>>>,
    task: JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Server {
    /// `answer` gets every request; what it leaves out is answered like a small MCP server of 2025.
    pub async fn start<F>(answer: impl Fn(Got) -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Option<Response>> + Send + 'static,
    {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let answer: Answer = Arc::new(move |got| Box::pin(answer(got)));
        let got = Arc::new(Mutex::new(Vec::new()));
        let seen = got.clone();
        let app = Router::new().fallback(move |request: Request| {
            let (answer, seen) = (answer.clone(), seen.clone());
            async move {
                let (head, body) = request.into_parts();
                let got = Got {
                    verb: head.method,
                    path: head.uri.path().to_owned(),
                    headers: head.headers,
                    body: axum::body::to_bytes(body, 1 << 20).await.unwrap(),
                };
                seen.lock().unwrap().push(got.clone());
                match answer(got.clone()).await {
                    Some(response) => response,
                    None => usual(&got),
                }
            }
        });
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { base, got, task }
    }

    /// A server whose answers need no waiting.
    pub async fn new(answer: impl Fn(&Got) -> Option<Response> + Send + Sync + 'static) -> Self {
        Self::start(move |got| std::future::ready(answer(&got))).await
    }

    pub fn url(&self) -> String {
        format!("{}/mcp", self.base)
    }

    pub fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }

    pub fn paths(&self) -> Vec<String> {
        self.got().into_iter().map(|got| got.path).collect()
    }
}

fn usual(got: &Got) -> Response {
    if got.verb != Method::POST {
        return status(405);
    }
    let message = got.message();
    if message.get("id").is_none() {
        return status(202);
    }
    if got.method() == "initialize" {
        return got.reply(initialized(
            json!({"tools": {}}),
            json!({"name": "fixture", "version": "1"}),
        ));
    }
    let error = json!({"code": -32601, "message": "Method not found"});
    json_response(
        200,
        &json!({"jsonrpc": "2.0", "id": message["id"], "error": error}),
    )
}

pub fn initialized(capabilities: Value, server: Value) -> Value {
    json!({"protocolVersion": "2025-06-18", "capabilities": capabilities, "serverInfo": server})
}

/// A tool without parameters.
pub fn plain_tool(name: &str) -> Value {
    json!({"name": name, "inputSchema": {"type": "object", "properties": {}}})
}

pub fn text_result(text: &str) -> Value {
    json!({"content": [{"type": "text", "text": text}]})
}

pub fn servers(entries: impl IntoIterator<Item = (&'static str, Value)>) -> McpServers {
    entries
        .into_iter()
        .map(|(id, config)| (id.to_owned(), config))
        .collect()
}

pub async fn connect(cwd: &Path, entries: McpServers) -> McpSessionRuntime {
    connect_mcp_servers(entries, cwd, McpSessionOptions::default()).await
}

/// One server under the id `remote`.
pub async fn connect_to(server: &Server) -> McpSessionRuntime {
    connect(
        Path::new("."),
        servers([("remote", json!({"url": server.url()}))]),
    )
    .await
}

pub fn tool(runtime: &McpSessionRuntime, name: &str) -> Arc<dyn Tool> {
    let found = runtime
        .tools()
        .into_iter()
        .find(|tool| tool.spec().name == name);
    found.unwrap_or_else(|| panic!("no tool {name} in {:?}", tool_names(runtime)))
}

pub fn tool_names(runtime: &McpSessionRuntime) -> Vec<String> {
    runtime
        .tools()
        .iter()
        .map(|tool| tool.spec().name.clone())
        .collect()
}

pub async fn call(runtime: &McpSessionRuntime, name: &str, args: Value) -> ToolResult {
    tool(runtime, name)
        .execute(args, tool_context(Path::new(".")))
        .await
        .unwrap()
}

/// The state of the only server.
pub fn state(runtime: &McpSessionRuntime) -> McpServerStatus {
    let mut statuses = runtime.statuses();
    assert_eq!(statuses.len(), 1);
    statuses.remove(0)
}

pub async fn until(what: &str, check: impl Fn() -> bool) {
    let wait = async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    if tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .is_err()
    {
        panic!("not in time: {what}");
    }
}

pub fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(object) => object,
        other => panic!("not an object: {other}"),
    }
}
