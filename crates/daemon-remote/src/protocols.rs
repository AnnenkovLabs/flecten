//! The custom schemes of the desktop window, served to a paired browser: summaries and module
//! frames, widgets of MCP apps, and workspace media.

use std::path::Path;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue, header};
use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use fl_base::Result;
use fl_daemon_core::{header as request_header, not_found};
use serde_json::Value;

use crate::files::{resource_root, text_response};
use crate::media::{MediaRequest, workspace_media};

/// Keep equal to `SUMMARY_CSP` of the window's sanitizer.
const SUMMARY_CSP: &str = "default-src 'none'; base-uri 'none'; connect-src 'none'; font-src data:; form-action 'none'; frame-src 'none'; img-src data: blob:; media-src data: blob:; object-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; worker-src 'none'";
pub(crate) const MODULE_FRAME: &str = include_str!("../assets/module-frame.html");
pub(crate) const MCP_APP_FRAME: &str = include_str!("../assets/mcp-app-frame.html");

fn document(headers: &[(HeaderName, String)], body: String) -> Response {
    let mut response = Response::new(Body::from(body));
    let map = response.headers_mut();
    map.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    map.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    for (name, value) in headers {
        if let Ok(value) = HeaderValue::from_str(value) {
            map.insert(name.clone(), value);
        }
    }
    response
}

/// The shell of a summary with the scripts of the installation inside it.
async fn summary_shell() -> std::io::Result<String> {
    let folder = resource_root().join("shell");
    let script = async |name: &str| {
        let text = tokio::fs::read_to_string(folder.join(name)).await?;
        std::io::Result::Ok(text.replace("</script", "<\\/script"))
    };
    let kit = script("summary-kit.js").await?;
    let interactions = script("summary-interactions.js").await?;
    let runtime = script("summary-runtime.js").await?;
    Ok([
        "<!doctype html><html lang=\"ru\"><head><meta charset=\"utf-8\">",
        "<meta name=\"color-scheme\" content=\"dark\">",
        "<style>html,body{margin:0;max-width:100%;background:transparent}",
        "body{color:#f0efed;font-family:system-ui,sans-serif}#summary-root{max-width:100%}</style>",
        "</head><body><div id=\"summary-root\" class=\"markdown summary\"></div>",
        &format!("<script>{kit}</script>"),
        &format!("<script>(() => {{\n{interactions}\n{runtime}\n}})();</script>"),
        "</body></html>",
    ]
    .concat())
}

async fn summary(host: &str) -> Response {
    // The same flags as on the iframe: a module submits its own forms, a summary has none.
    let (body, sandbox) = match host {
        "module" => (MODULE_FRAME.to_owned(), "allow-scripts allow-forms"),
        "shell" => match summary_shell().await {
            Ok(body) => (body, "allow-scripts"),
            Err(_) => return text_response(503, "Flecten UI is unavailable"),
        },
        _ => return text_response(404, "Not found"),
    };
    let csp = format!("{SUMMARY_CSP}; sandbox {sandbox}");
    document(&[(header::CONTENT_SECURITY_POLICY, csp)], body)
}

fn label(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// A whole host source: scheme, host (one leading `*.` allowed), port, path. Anything else is
/// dropped, so a server cannot smuggle a second directive or a keyword into the header. Plain
/// `http` and `ws` are kept for loopback only.
fn host_source(value: &str) -> bool {
    let Some((scheme, rest)) = value.split_once("://") else {
        return false;
    };
    let scheme = scheme.to_ascii_lowercase();
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = match authority.strip_prefix("[::1]") {
        Some(after) => ("[::1]", after),
        None => authority.split_at(authority.find(':').unwrap_or(authority.len())),
    };
    let host = host.to_ascii_lowercase();
    let named = host == "[::1]"
        || host
            .strip_prefix("*.")
            .unwrap_or(&host)
            .split('.')
            .all(label);
    let ported = port.is_empty()
        || port.strip_prefix(':').is_some_and(|port| {
            port == "*"
                || ((1..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit()))
        });
    let pathed = path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/-._~%!$&()*+=:@".contains(c));
    let loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]")
        || host.ends_with(".localhost");
    let allowed = matches!(scheme.as_str(), "https" | "wss")
        || (matches!(scheme.as_str(), "http" | "ws") && loopback);
    named && ported && pathed && allowed && value.len() <= 512
}

fn sources(list: &Value) -> Vec<&str> {
    let list = list.as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter()
        .take(100)
        .filter_map(Value::as_str)
        .filter(|value| host_source(value))
        .collect()
}

/// The policy of a widget. Here its frame would share the origin of the app, so `'self'` stands
/// for nothing.
pub(crate) fn mcp_app_csp(csp: &Value) -> String {
    let connect = sources(&csp["connectDomains"]);
    let resource = sources(&csp["resourceDomains"]);
    let frame = sources(&csp["frameDomains"]);
    let base = sources(&csp["baseUriDomains"]);
    let directive = |name: &str, fixed: &[&str], more: &[&str]| {
        let values: Vec<&str> = fixed.iter().chain(more).copied().collect();
        if values.is_empty() {
            format!("{name} 'none'")
        } else {
            format!("{name} {}", values.join(" "))
        }
    };
    [
        "default-src 'none'".to_owned(),
        directive(
            "script-src",
            &["'unsafe-inline'", "'unsafe-eval'", "blob:", "data:"],
            &resource,
        ),
        directive("worker-src", &["blob:"], &resource),
        directive(
            "style-src",
            &["'unsafe-inline'", "blob:", "data:"],
            &resource,
        ),
        directive("img-src", &["data:", "blob:"], &resource),
        directive("font-src", &["data:", "blob:"], &resource),
        directive("media-src", &["data:", "blob:"], &resource),
        directive("connect-src", &[], &connect),
        directive("frame-src", &[], &frame),
        "object-src 'none'".to_owned(),
        directive("base-uri", &[], &base),
        directive("form-action", &[], &[]),
        "sandbox allow-scripts allow-forms".to_owned(),
    ]
    .join("; ")
}

fn declared(query: &str) -> Value {
    let param = url::form_urlencoded::parse(query.as_bytes())
        .find(|(key, _)| key == "csp")
        .map(|(_, value)| value.into_owned())
        .unwrap_or_default();
    if param.len() > 64 * 1024 {
        return Value::Null;
    }
    URL_SAFE_NO_PAD
        .decode(param.trim_end_matches('='))
        .ok()
        .and_then(|bytes| fl_base::json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn mcp_app(host: &str, query: &str) -> Response {
    let token = host.len() == 32
        && host
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !token {
        return text_response(404, "Not found");
    }
    let meta = declared(query);
    let clipboard = meta["permissions"]["clipboardWrite"] == Value::Bool(true)
        || meta["permissions"]["clipboardWrite"].is_object();
    let policy = format!(
        "camera=(), microphone=(), geolocation=(), clipboard-write=({})",
        if clipboard { "self" } else { "" }
    );
    let headers = [
        (header::CONTENT_SECURITY_POLICY, mcp_app_csp(&meta["csp"])),
        (HeaderName::from_static("permissions-policy"), policy),
        (header::REFERRER_POLICY, "no-referrer".to_owned()),
    ];
    document(&headers, MCP_APP_FRAME.to_owned())
}

/// `/api/workspaces/<id>/protocol/<scheme>/<host>/...`: what the window loads from that scheme.
pub(crate) async fn protocol(
    request: Request,
    cwd: &str,
    personal: &Path,
    scheme: &str,
    rest: &[&str],
) -> Result<Response> {
    let known = matches!(scheme, "flecten-summary" | "flecten-media" | "flecten-app");
    let Some(host) = rest.first().filter(|host| known && !host.is_empty()) else {
        return Err(not_found());
    };
    let query = request.uri().query().unwrap_or_default().to_owned();
    let head = request.method() == "HEAD";
    let range = request_header(&request, "range");
    drop(request);
    let bare = rest[1..].concat().is_empty() && rest.len() <= 2;
    Ok(match scheme {
        "flecten-app" if bare => mcp_app(host, &query),
        "flecten-summary" if bare => summary(host).await,
        "flecten-media" => {
            let media = MediaRequest {
                host,
                query: &query,
                head,
                range,
            };
            workspace_media(cwd, personal, media).await
        }
        _ => text_response(404, "Not found"),
    })
}
