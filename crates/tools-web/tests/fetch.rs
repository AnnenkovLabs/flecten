use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::BoxFuture;
use fl_base::testing::temp_dir;
use fl_events::ToolResult;
use fl_ports::testing::tool_context;
use fl_ports::{MemoryAccess, SandboxDecision, SandboxPolicy, ToolContext};
use fl_tools_web::web_fetch_tool;
use serde_json::{Value, json};

use crate::server::{Reply, serve};

/// Allows every host, so that only the address rules of the tool block.
struct OpenNetwork(PathBuf, bool);

fn decision(allowed: bool) -> SandboxDecision {
    SandboxDecision {
        allowed,
        reason: "network is off".into(),
    }
}

impl SandboxPolicy for OpenNetwork {
    fn workspace_root(&self) -> &Path {
        &self.0
    }
    fn allow_network(&self) -> bool {
        self.1
    }
    fn env_allowlist(&self) -> &[String] {
        &[]
    }
    fn external_paths(&self) -> &[PathBuf] {
        &[]
    }
    fn with_external_paths(&self, _: &[PathBuf]) -> Arc<dyn SandboxPolicy> {
        Arc::new(Self(self.0.clone(), self.1))
    }
    fn check_read<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, SandboxDecision> {
        Box::pin(async { decision(true) })
    }
    fn check_write<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, SandboxDecision> {
        Box::pin(async { decision(true) })
    }
    fn check_memory(&self, _: MemoryAccess) -> BoxFuture<'_, SandboxDecision> {
        Box::pin(async { decision(true) })
    }
    fn check_shell(&self, _: &str, _: Option<&Path>) -> SandboxDecision {
        decision(true)
    }
    fn check_network(&self, _: &str) -> SandboxDecision {
        decision(self.1)
    }
}

async fn fetch(url: &str, context: ToolContext) -> ToolResult {
    let tool = web_fetch_tool().expect("the tool");
    tool.execute(json!({ "url": url }), context)
        .await
        .expect("a result")
}

fn data(result: &ToolResult) -> &Value {
    result.data.as_ref().expect("data")
}

#[tokio::test]
async fn returns_a_page_as_markdown_in_its_encoding() {
    let (base, _) = serve(|_| {
        let body = b"<title>T</title><h1>\xcf\xf0\xe8</h1>".to_vec();
        Reply::new("200 OK", "text/html; charset=windows-1251", body)
    })
    .await;
    let dir = temp_dir();
    let url = format!("{base}/page#part");
    let result = fetch(&url, tool_context(&dir)).await;
    assert_eq!(
        result.output,
        format!(
            "Title: T\nURL: {base}/page\nContent-Type: text/html; charset=windows-1251\n\n# \u{41f}\u{440}\u{438}"
        )
    );
    assert_eq!(data(&result)["url"], url);
}

#[tokio::test]
async fn refuses_errors_and_binary_bodies_and_caps_the_size() {
    let (base, _) = serve(|path| match path {
        "/missing" => Reply::new("404 Not Found", "text/plain", "no"),
        "/image" => Reply::new("200 OK", "image/png", "png"),
        _ => Reply::new("200 OK", "text/plain", vec![b'a'; 2 * 1024 * 1024 + 1]),
    })
    .await;
    let dir = temp_dir();
    let missing = fetch(&format!("{base}/missing"), tool_context(&dir)).await;
    assert_eq!(
        missing.error,
        Some(format!("HTTP 404 Not Found for {base}/missing"))
    );
    assert_eq!(data(&missing)["status"], 404);
    let image = fetch(&format!("{base}/image"), tool_context(&dir)).await;
    assert!(
        image
            .error
            .expect("an error")
            .starts_with("Unsupported content type image/png")
    );
    let big = fetch(&format!("{base}/big"), tool_context(&dir)).await;
    assert_eq!(data(&big)["bytes"], 2 * 1024 * 1024);
    assert!(big.output.contains("[response truncated at 2MB]\n"));
}

#[tokio::test]
async fn blocks_private_addresses_under_a_sandbox_and_after_a_redirect() {
    let (base, seen) = serve(|_| {
        let mut reply = Reply::new("302 Found", "text/plain", "");
        reply
            .headers
            .push(("location", "http://169.254.169.254/latest/".into()));
        reply
    })
    .await;
    let dir = temp_dir();
    let sandboxed = |allowed| {
        let mut context = tool_context(&dir);
        context.boundary.sandbox = Some(Arc::new(OpenNetwork(dir.to_path_buf(), allowed)));
        context
    };
    let direct = fetch(&base, sandboxed(true)).await;
    assert_eq!(
        direct.error.as_deref(),
        Some("Blocked private or local address: 127.0.0.1")
    );
    let local = fetch("http://localhost:9/", sandboxed(true)).await;
    assert_eq!(
        local.error.as_deref(),
        Some("Blocked local hostname: localhost")
    );
    let denied = fetch("https://example.com/", sandboxed(false)).await;
    assert_eq!(
        denied.error.as_deref(),
        Some("Network access denied for \"example.com\": network is off")
    );
    assert_eq!(data(&denied)["errorKind"], "sandbox");
    assert!(seen.lock().expect("the log").is_empty());

    let redirected = fetch(&base, tool_context(&dir)).await;
    assert_eq!(
        redirected.error.as_deref(),
        Some("Blocked private or local address: 169.254.169.254")
    );
}

#[tokio::test]
async fn stops_on_abort() {
    let dir = temp_dir();
    let context = tool_context(&dir);
    context.signal.cancel();
    let result = fetch("http://127.0.0.1:9/", context).await;
    assert_eq!(
        result.error.as_deref(),
        Some("Fetch aborted: http://127.0.0.1:9/")
    );
}

#[test]
fn accepts_only_http_addresses() {
    let tool = web_fetch_tool().expect("the tool");
    assert!(tool.refine(json!({ "url": "https://a.dev" })).is_ok());
    assert!(tool.refine(json!({ "url": "file:///etc/passwd" })).is_err());
    assert!(tool.refine(json!({ "url": "a.dev" })).is_err());
}
