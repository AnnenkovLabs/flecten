//! What the browser may load and upload: the same checks as `read` and `web_fetch`.

use std::path::PathBuf;

use fl_base::{Error, Result};
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest, ToolSafety};
use fl_ports::ToolContext;
use fl_tool_util::{SearchContext, can_read_search_path, is_inside, resolve_tool_path};
use url::Url;

/// A file may go to a page only where reading it needs no question.
pub(crate) async fn readable_file(path: &str, context: &ToolContext) -> Result<PathBuf> {
    let resolved = resolve_tool_path(&context.cwd, path);
    let asks = context.permissions.as_ref().is_some_and(|permissions| {
        let cwd = context.cwd.to_string_lossy();
        let inside = is_inside(&context.cwd, &resolved, &context.authorized_external_paths);
        let request = PermissionRequest {
            path: Some(resolved.to_string_lossy().into_owned()),
            session_id: Some(context.owner_session().to_owned()),
            safety: Some(if inside {
                ToolSafety::Bounded
            } else {
                ToolSafety::Unbounded
            }),
            ..PermissionRequest::new(PermissionAction::Read, "read", &cwd)
        };
        permissions.check(&request).policy != PermissionPolicy::Allow
    });
    if asks || !can_read_search_path(&SearchContext::from(context), &resolved, "read").await {
        return Err(Error::invalid(format!(
            "The browser may not read {}. Copy what is needed into the project and use that file.",
            resolved.display()
        )));
    }
    Ok(resolved)
}

/// The address to open, or an error that says why not. A bare host gets a scheme, and a path
/// belongs to the site of `page`.
pub(crate) async fn openable_url(
    input: &str,
    context: &ToolContext,
    page: Option<&str>,
) -> Result<String> {
    let not_an_address = || Error::invalid(format!("Not an address: {input}"));
    let given = fl_base::strings::trim(input);
    let site = page.filter(|page| given.starts_with('/') && page.starts_with("http"));
    let text = match site.and_then(|page| Url::parse(page).ok()) {
        Some(page) => page.join(given).map_err(|_| not_an_address())?.to_string(),
        None => given.to_owned(),
    };
    if text == "about:blank" {
        return Ok(text);
    }
    let local = ["localhost", "127.0.0.1", "[::1]"];
    let full = if text.contains("://") {
        text
    } else if local.iter().any(|host| text.starts_with(host)) {
        format!("http://{text}")
    } else {
        format!("https://{text}")
    };
    let url = Url::parse(&full).map_err(|_| not_an_address())?;
    match url.scheme() {
        "file" => {
            let path = url.to_file_path().map_err(|()| not_an_address())?;
            let path = readable_file(&path.to_string_lossy(), context).await?;
            let url = Url::from_file_path(path).map_err(|()| not_an_address())?;
            return Ok(url.into());
        }
        "http" | "https" => {}
        other => {
            return Err(Error::invalid(format!(
                "Unsupported URL protocol: {other}:"
            )));
        }
    }
    if let Some(sandbox) = context.current_boundary().sandbox {
        let host = url.host_str().unwrap_or_default();
        let decision = sandbox.check_network(host);
        if !decision.allowed {
            let reason = decision.reason;
            return Err(Error::invalid(format!(
                "Network access denied for \"{host}\": {reason}"
            )));
        }
    }
    Ok(url.into())
}
