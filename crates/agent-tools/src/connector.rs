//! MCP servers: their state, reconnecting, signing in and their resources.

use std::sync::Arc;
use std::time::Duration;

use fl_base::markdown::markdown_value;
use fl_base::redact::redact;
use fl_base::{Error, Result, utf16};
use fl_events::ToolResult;
use fl_events::approval::PermissionAction;
use fl_events::tool::{Provenance, UntrustedSource};
use fl_ports::{Tool, ToolRisk};
use fl_proto::mcp::{McpAccess, McpProblemKind, McpServerState, McpServerView, mcp_tool_name};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app_tool::{fail, ok, text, tool};
use crate::host::AgentHost;

const RESOURCE_LIMIT: usize = 100;
const LINE_UNITS: usize = 400;
const NONE: &str = "No MCP servers are active. The user adds them in Settings > MCP; in a folder that is not trusted yet they stay off.";

#[derive(Deserialize)]
struct Authorization {
    #[serde(default)]
    server: String,
    state: String,
    url: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resource {
    uri: String,
    #[serde(default)]
    name: String,
    mime_type: Option<String>,
    description: Option<String>,
}

#[derive(Deserialize)]
struct Catalog {
    server: String,
    #[serde(default)]
    resources: Vec<Resource>,
    #[serde(default)]
    prompts: Vec<Value>,
}

#[derive(Deserialize)]
struct View {
    servers: Vec<McpServerView>,
    #[serde(default)]
    authorizations: Vec<Authorization>,
    #[serde(default)]
    catalogs: Vec<Catalog>,
}

async fn view(host: &AgentHost, command: &str, id: Option<&str>) -> Result<View> {
    let args = id.map_or(Value::Null, |id| json!({"id": id}));
    host.read(command, args, "mcp").await
}

/// Errors and names come from the server: one line, secrets masked, never the address or headers.
fn clean(text: &str) -> String {
    let line = redact(text).replace('\n', " ");
    utf16::head(&line, LINE_UNITS).to_owned()
}

fn to_do(server: &McpServerView, sign_in: Option<&Authorization>) -> String {
    if sign_in.is_some_and(|sign_in| sign_in.state == "pending") {
        return "- to do: the sign-in is open; the user finishes it in their browser".to_owned();
    }
    let Some(problem) = &server.problem else {
        return String::new();
    };
    match problem.kind {
        McpProblemKind::SignIn => "- to do: the user signs in; start it with connector_sign_in, or they use Settings > MCP".to_owned(),
        McpProblemKind::KeyRejected => "- to do: the server refused the key; the user replaces it in Settings > MCP".to_owned(),
        McpProblemKind::ClientId => "- to do: the user enters a client id for this server in Settings > MCP".to_owned(),
        McpProblemKind::RuntimeMissing => format!(
            "- to do: {} has to be installed on this computer",
            markdown_value(problem.command.as_deref().unwrap_or("its program"))
        ),
        _ => String::new(),
    }
}

fn describe(server: &McpServerView, all: &View) -> String {
    let sign_in = all
        .authorizations
        .iter()
        .find(|entry| entry.server == server.id);
    let catalog = all.catalogs.iter().find(|entry| entry.server == server.id);
    let usable = server
        .tools
        .iter()
        .filter(|tool| tool.access != McpAccess::Off && tool.app_only != Some(true))
        .count();
    let state = if !server.enabled {
        "turned off"
    } else if server.state == McpServerState::Ready {
        "connected"
    } else {
        server.state.as_str()
    };
    let offered = if usable == server.tools.len() {
        String::new()
    } else {
        format!(" of {} offered", server.tools.len())
    };
    let count = |name: &str, count: Option<usize>| match count {
        Some(count) if count > 0 => format!("- {name}: {count}"),
        _ => String::new(),
    };
    let lines = [
        format!("## {}", markdown_value(&server.id)),
        format!("- state: {state}"),
        format!("- tools: {usable}{offered}"),
        count("resources", catalog.map(|catalog| catalog.resources.len())),
        count("prompts", catalog.map(|catalog| catalog.prompts.len())),
        server
            .problem
            .as_ref()
            .map(|problem| format!("- reason: {}", clean(&problem.detail)))
            .unwrap_or_default(),
        sign_in
            .filter(|sign_in| sign_in.state == "error")
            .map(|sign_in| {
                let error = sign_in.error.as_deref().unwrap_or("unknown reason");
                format!("- sign-in failed: {}", clean(error))
            })
            .unwrap_or_default(),
        to_do(server, sign_in),
    ];
    lines
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn from_servers(mut result: ToolResult, reference: &str) -> ToolResult {
    result.provenance = Some(Provenance {
        source: UntrustedSource::Mcp,
        reference: Some(reference.to_owned()),
    });
    result
}

fn report(all: &View, servers: &[&McpServerView]) -> Result<ToolResult> {
    let output = if servers.is_empty() {
        NONE.to_owned()
    } else {
        let described: Vec<_> = servers.iter().map(|server| describe(server, all)).collect();
        described.join("\n\n")
    };
    Ok(from_servers(ToolResult::ok(output), "connector status"))
}

/// The server with this id, or an error naming the ones that exist.
fn one<'a>(all: &'a View, id: &str) -> Result<&'a McpServerView> {
    if let Some(found) = all.servers.iter().find(|server| server.id == id) {
        return Ok(found);
    }
    let known: Vec<_> = all
        .servers
        .iter()
        .map(|server| server.id.as_str())
        .collect();
    Err(Error::invalid(if known.is_empty() {
        NONE.to_owned()
    } else {
        format!("There is no server {id}. Servers: {}.", known.join(", "))
    }))
}

fn resources(all: &View, server: Option<&str>) -> String {
    let mut left = RESOURCE_LIMIT;
    let sections: Vec<String> = all
        .catalogs
        .iter()
        .filter(|catalog| {
            !catalog.resources.is_empty() && server.is_none_or(|one| one == catalog.server)
        })
        .map(|catalog| {
            let listed = catalog.resources.len().min(left);
            left -= listed;
            let mut lines = vec![
                format!("## {}", markdown_value(&catalog.server)),
                format!(
                    "Read one with the tool {}.",
                    mcp_tool_name(&catalog.server, "read_resource")
                ),
            ];
            lines.extend(catalog.resources.iter().take(listed).map(|resource| {
                let kind = resource
                    .mime_type
                    .as_deref()
                    .filter(|kind| !kind.is_empty())
                    .map(|kind| format!(" ({})", clean(kind)))
                    .unwrap_or_default();
                let about = resource
                    .description
                    .as_deref()
                    .filter(|about| !about.is_empty())
                    .map(|about| format!(". {}", clean(about)))
                    .unwrap_or_default();
                format!(
                    "- {}: {}{kind}{about}",
                    markdown_value(&redact(&resource.uri)),
                    clean(&resource.name)
                )
            }));
            let more = catalog.resources.len() - listed;
            if more > 0 {
                lines.push(format!("- {more} more not shown"));
            }
            lines.join("\n")
        })
        .collect();
    if sections.is_empty() {
        "No connected server offers resources.".to_owned()
    } else {
        sections.join("\n\n")
    }
}

#[derive(Deserialize)]
struct Nothing {}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
struct Server {
    server: Option<String>,
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(host, fl_base::schema!("tools/connector_status.json"), |host, _: Nothing, _| async move {
            let all = view(&host, "mcp.status", None).await?;
            report(&all, &all.servers.iter().collect::<Vec<_>>())
        })?
        .reads()
        .shared(),
        tool(host, fl_base::schema!("tools/connector_reconnect.json"), |host, args: Id, _| async move {
            one(&view(&host, "mcp.status", None).await?, &args.id)?;
            let after = view(&host, "mcp.reconnect", Some(&args.id)).await?;
            report(&after, &[one(&after, &args.id)?])
        })?
        .needs(PermissionAction::Network)
        .limit(Duration::from_secs(180))
        .shared(),
        tool(host, fl_base::schema!("tools/connector_sign_in.json"), |host, args: Id, _| async move {
            let id = args.id;
            one(&view(&host, "mcp.status", None).await?, &id)?;
            let authorization: Authorization = host
                .read("mcp.oauth.start", json!({"id": id}), "authorization")
                .await?;
            if authorization.state == "authorized" {
                return ok(format!("Server {id} is already signed in."));
            }
            match authorization.url.filter(|url| !url.is_empty()) {
                // Not redacted: the link must arrive whole, and it carries no token.
                Some(url) if authorization.state != "error" => ok(format!(
                    "Give the user this link to sign in themselves. The server connects on its own afterwards.\n\n[Sign in to {id}](<{url}>)"
                )),
                _ => fail(format!(
                    "Sign-in of {id} could not start: {}. The user can check the server in Settings > MCP.",
                    clean(authorization.error.as_deref().unwrap_or("no sign-in page was offered"))
                )),
            }
        })?
        .needs(PermissionAction::Network)
        .risky(|args| {
            Some(ToolRisk {
                label: "Sign in to a connector".to_owned(),
                detail: format!("Starts the sign-in of MCP server {}.", text(args, "id")),
            })
        })
        .shared(),
        tool(host, fl_base::schema!("tools/connector_list_resources.json"), |host, args: Server, _| async move {
            let all = view(&host, "mcp.status", None).await?;
            if let Some(server) = &args.server {
                one(&all, server)?;
            }
            let listed = ToolResult::ok(resources(&all, args.server.as_deref()));
            Ok(from_servers(listed, "resource list"))
        })?
        .reads()
        .shared(),
    ])
}
