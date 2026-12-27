//! The two tools as the registry sees them.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{ArgumentIssue, ArgumentStep, Tool, ToolContext, ToolSpec};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::fetch::{Failure, fetch_page};
use crate::html::collapse_inline;
use crate::markdown::{Page, html_to_markdown};
use crate::search::{SearchArgs, execute_web_search};

const TIMEOUT_MS: u64 = 20_000;

/// The `web_fetch` tool.
pub fn web_fetch_tool() -> Result<Arc<dyn Tool>> {
    let spec = ToolSpec::parse(&fl_base::schema!("tools/web_fetch.json"))?;
    Ok(Arc::new(WebFetch(spec)))
}

/// The `web_search` tool.
pub fn web_search_tool() -> Result<Arc<dyn Tool>> {
    let spec = ToolSpec::parse(&fl_base::schema!("tools/web_search.json"))?;
    Ok(Arc::new(WebSearch(spec)))
}

fn web_provenance(args: &Value, key: &str) -> Option<Provenance> {
    let reference = args.get(key).and_then(Value::as_str).map(str::to_owned);
    Some(Provenance {
        source: UntrustedSource::Web,
        reference,
    })
}

struct WebFetch(ToolSpec);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchArgs {
    url: String,
    #[serde(default)]
    timeout_ms: Option<f64>,
}

impl Tool for WebFetch {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn refine(&self, args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        let url = args.get("url").and_then(Value::as_str).unwrap_or_default();
        if Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https")) {
            return Ok(args);
        }
        Err(vec![ArgumentIssue {
            path: vec![ArgumentStep::Key("url".into())],
            message: "Provide an absolute HTTP or HTTPS URL.".into(),
            unknown_keys: Vec::new(),
        }])
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        web_provenance(args, "url")
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move {
            let args: FetchArgs = fl_base::json::read(args)?;
            Ok(fetch(args, context).await)
        })
    }
}

async fn fetch(args: FetchArgs, context: ToolContext) -> ToolResult {
    let timeout = args.timeout_ms.map_or(TIMEOUT_MS, |ms| ms as u64);
    let sandbox = context.current_boundary().sandbox;
    let page = fetch_page(
        &args.url,
        sandbox,
        &context.signal,
        Duration::from_millis(timeout),
    )
    .await;
    let page = match page {
        Ok(page) => page,
        Err(Failure { error, data }) => {
            return ToolResult {
                error: Some(error),
                data: Some(data),
                ..ToolResult::default()
            };
        }
    };
    let start = page
        .body
        .trim_start()
        .get(..14)
        .unwrap_or(page.body.trim_start());
    let start = start.to_ascii_lowercase();
    let is_html = page.content_type.to_ascii_lowercase().contains("html")
        || ["<!doctype html", "<html", "<head", "<body"]
            .iter()
            .any(|p| start.starts_with(p));
    let Page { title, markdown } = if is_html {
        html_to_markdown(&page.body, Some(&page.url))
    } else {
        Page {
            title: String::new(),
            markdown: fl_base::strings::trim(&page.body).to_owned(),
        }
    };
    let shown = if title.is_empty() {
        "(untitled)"
    } else {
        &title
    };
    let kind = if page.content_type.is_empty() {
        "unknown"
    } else {
        &page.content_type
    };
    let note = if page.truncated {
        "[response truncated at 2MB]\n"
    } else {
        ""
    };
    let output = format!(
        "Title: {shown}\nURL: {}\nContent-Type: {kind}\n{note}\n{markdown}",
        page.url
    );
    let data = json!({
        "kind": "web_fetch",
        "url": args.url,
        "finalUrl": page.url,
        "title": title,
        "status": page.status,
        "contentType": page.content_type,
        "bytes": page.body.len(),
        "truncated": page.truncated,
    });
    ToolResult {
        data: Some(data),
        ..ToolResult::ok(output)
    }
}

struct WebSearch(ToolSpec);

impl Tool for WebSearch {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn provenance(&self, args: &Value) -> Option<Provenance> {
        web_provenance(args, "query")
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move {
            let args: SearchArgs = fl_base::json::read(args)?;
            Ok(search(args, context).await)
        })
    }
}

async fn search(args: SearchArgs, context: ToolContext) -> ToolResult {
    let found = match execute_web_search(&args, &context).await {
        Ok(found) => found,
        Err(error) => return failed(error),
    };
    let provider = found.provider.as_str();
    let mut data = json!({ "kind": "web_search", "query": args.query, "provider": provider });
    let mut lines = Vec::new();
    if let Some(from) = found.fallback_from {
        let from = from.as_str();
        let reason = found.fallback_reason.unwrap_or_default();
        lines.push(format!(
            "[Provider: {provider} (fallback from {from}: {reason})]"
        ));
        data["fallbackFrom"] = json!(from);
        data["fallbackReason"] = json!(reason);
    }
    if let Some(age) = found.unfiltered_age {
        let age = age.as_str();
        lines.push(format!(
            "[{provider} cannot filter by the last {age}: results may be of any date]"
        ));
        data["unfilteredAge"] = json!(age);
    }
    if !lines.is_empty() {
        lines.push(String::new());
    }
    if let Some(answer) = &found.answer {
        lines.push(format!("Summary ({provider}): {answer}"));
        lines.push(String::new());
        data["answer"] = json!(answer);
    } else if found.results.is_empty() {
        lines.push("No search results.".into());
    }
    for (index, hit) in found.results.iter().enumerate() {
        lines.push(format!("{}. {}", index + 1, collapse_inline(&hit.title)));
        lines.push(format!("   {}", hit.url));
        excerpt_lines(&hit.snippet, &mut lines);
    }
    data["results"] = json!(found.results);
    ToolResult {
        data: Some(data),
        ..ToolResult::ok(lines.join("\n"))
    }
}

/// A description on one line under its result. A longer text of the page is quoted, so that no
/// line of it reads as another result.
fn excerpt_lines(snippet: &str, lines: &mut Vec<String>) {
    let mut text = snippet.lines().filter(|line| !line.trim().is_empty());
    let (Some(first), second) = (text.next(), text.next()) else {
        return;
    };
    match second {
        None => lines.push(format!("   {first}")),
        Some(second) => {
            let all = [first, second].into_iter().chain(text);
            lines.extend(all.map(|line| format!("   > {line}")));
        }
    }
}

/// The result of a search that no provider answered, with what a retry needs to know.
fn failed(error: fl_base::Error) -> ToolResult {
    let mut data = json!({ "errorCode": error.code });
    let retry = error.retry();
    if retry.allowed {
        data["errorKind"] = "transient".into();
    }
    if let Some(after) = retry.after {
        data["retryAfterMs"] = json!(after.as_millis() as u64);
    }
    ToolResult {
        error: Some(error.message),
        data: Some(data),
        ..ToolResult::default()
    }
}
