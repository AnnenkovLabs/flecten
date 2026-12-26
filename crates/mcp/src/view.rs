//! The servers as the settings window shows them.

use std::collections::HashMap;

use fl_base::redact::Redactor;
use fl_base::strings::locale_compare;
use fl_config::McpServerConfig;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};
use fl_events::mcp_status::{McpServerState, McpServerStatus};
use fl_proto::mcp::{McpAccess, McpKind, McpProblem, McpServerView, McpToolView, mcp_tool_name};
use url::Url;

use crate::app_meta::mcp_app_meta;
use crate::connection::{LoadedTool, McpConnection, parse_session_config};
use crate::exposure::tool_excluded;
use crate::icon::mcp_tool_icon;
use crate::problem::invalid_config_problem;
use crate::session::{McpServers, McpSessionRuntime};

/// What the sign-in of a remote server knows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct McpSignIn {
    pub signed_in: bool,
    pub problem: Option<McpProblem>,
}

/// Everything the view is made of.
#[derive(Clone, Copy)]
pub struct McpViewInput<'a> {
    /// The saved servers, disabled ones included.
    pub servers: &'a McpServers,
    pub runtime: Option<&'a McpSessionRuntime>,
    /// The servers of modules with the names of the modules.
    pub modules: &'a [(McpSessionRuntime, String)],
    pub rules: &'a [PermissionRule],
    /// Whether a call of this tool runs without a question in the current access mode.
    pub free: &'a dyn Fn(&str) -> bool,
    pub authorization: &'a dyn Fn(&str) -> Option<McpSignIn>,
}

/// A rule that says nothing but what to do with one tool.
pub fn is_tool_rule(rule: &PermissionRule, tool: &str) -> bool {
    rule.action == PermissionAction::Mcp
        && rule.tool.as_deref() == Some(tool)
        && [
            &rule.path_prefix,
            &rule.risk,
            &rule.request_key,
            &rule.target,
            &rule.cwd,
        ]
        .iter()
        .all(|limit| limit.is_none())
}

/// The saved choice of the person for one tool: the strictest rule that names exactly this tool.
pub fn rule_access(rules: &[PermissionRule], tool: &str) -> McpAccess {
    let has = |policy| {
        rules
            .iter()
            .any(|rule| rule.policy == policy && is_tool_rule(rule, tool))
    };
    if has(PermissionPolicy::Deny) {
        McpAccess::Off
    } else if has(PermissionPolicy::Ask) {
        McpAccess::Ask
    } else if has(PermissionPolicy::Allow) {
        McpAccess::Allow
    } else {
        McpAccess::Default
    }
}

fn tool_view(
    connection: &McpConnection,
    tool: LoadedTool,
    input: &McpViewInput<'_>,
) -> McpToolView {
    let definition = tool.definition;
    let id = tool
        .name
        .unwrap_or_else(|| mcp_tool_name(connection.id(), &definition.name));
    let app = mcp_app_meta(definition.meta.as_ref());
    McpToolView {
        name: definition.name.clone(),
        title: definition.display_title().to_owned(),
        description: definition.description.clone().unwrap_or_default(),
        read_only: definition.annotations.read_only_hint,
        destructive: definition.annotations.destructive_hint,
        icon: mcp_tool_icon(&definition.icons),
        app: app.uri,
        app_only: (!app.model).then_some(true),
        free: (input.free)(&id).then_some(true),
        access: if tool_excluded(&connection.config(), &definition.name) {
            McpAccess::Off
        } else {
            rule_access(input.rules, &id)
        },
        id,
    }
}

fn encode_component(text: &str) -> String {
    let encode = |byte: u8| match byte {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => char::from(byte).to_string(),
        b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
            char::from(byte).to_string()
        }
        _ => format!("%{byte:02X}"),
    };
    text.bytes().map(encode).collect()
}

/// The address or command line, without query values or saved secrets.
pub fn mcp_target(config: &McpServerConfig) -> String {
    let hide = |text: &str, values: Vec<String>| Redactor::new(&values).text(text).into_owned();
    let http = match config {
        McpServerConfig::Stdio(stdio) => {
            let words: Vec<&str> = std::iter::once(&stdio.command)
                .chain(&stdio.args)
                .map(String::as_str)
                .collect();
            return hide(&words.join(" "), stdio.env.values().cloned().collect());
        }
        McpServerConfig::Http(http) => http,
    };
    // Settings accept only addresses that parse.
    let Ok(mut url) = Url::parse(&http.url) else {
        return String::new();
    };
    let names: Vec<String> = url
        .query_pairs()
        .map(|(name, _)| format!("{}=…", encode_component(&name)))
        .collect();
    // These fail only for addresses without a host, which hold no password.
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    let address = hide(url.as_str(), http.headers.values().cloned().collect());
    if names.is_empty() {
        address
    } else {
        format!("{address}?{}", names.join("&"))
    }
}

fn server_view(
    id: &str,
    config: &McpServerConfig,
    status: Option<&McpServerStatus>,
    connection: Option<&McpConnection>,
    input: &McpViewInput<'_>,
) -> McpServerView {
    let shared = config.shared();
    let (about, icon) = connection.map_or((None, None), |connection| {
        let state = connection.lock();
        (state.server.clone(), state.icon.clone())
    });
    let (website, description) =
        about.map_or((None, None), |about| (about.website_url, about.description));
    let given = |saved: Option<&str>, told: Option<String>| {
        saved
            .map(str::to_owned)
            .or(told)
            .filter(|text| !text.is_empty())
    };
    let enabled = config.enabled();
    let sign_in = config
        .is_http()
        .then(|| (input.authorization)(id))
        .flatten()
        .unwrap_or_default();
    let state = status
        .filter(|_| enabled)
        .map_or(McpServerState::Closed, |status| status.state);
    let problem = sign_in.problem.or_else(|| status?.problem.clone());
    let mut tools: Vec<McpToolView> = connection
        .filter(|_| enabled)
        .into_iter()
        .flat_map(|connection| {
            connection
                .tools()
                .into_iter()
                .map(|tool| tool_view(connection, tool, input))
        })
        .collect();
    tools.sort_by(|left, right| locale_compare(&left.title, &right.title));
    McpServerView {
        id: id.to_owned(),
        name: connection
            .and_then(McpConnection::name)
            .or_else(|| shared.name.map(str::to_owned))
            .unwrap_or_else(|| id.to_owned()),
        icon,
        website: given(shared.website, website),
        description: given(shared.description, description),
        kind: if config.is_http() {
            McpKind::Remote
        } else {
            McpKind::Local
        },
        target: mcp_target(config),
        enabled,
        module: None,
        state,
        problem: problem.filter(|_| state != McpServerState::Ready),
        signed_in: sign_in.signed_in.then_some(true),
        read_only: shared.read_only.then_some(true),
        protocol: status.and_then(|status| status.protocol.clone()),
        tools,
    }
}

fn unreadable(id: &str, remote: bool, problem: McpProblem) -> McpServerView {
    McpServerView {
        id: id.to_owned(),
        name: id.to_owned(),
        icon: None,
        website: None,
        description: None,
        kind: if remote {
            McpKind::Remote
        } else {
            McpKind::Local
        },
        target: String::new(),
        enabled: true,
        module: None,
        state: McpServerState::Failed,
        problem: Some(problem),
        signed_in: None,
        read_only: None,
        protocol: None,
        tools: Vec::new(),
    }
}

/// Every saved server, disabled ones too, followed by the servers that modules bring.
pub fn mcp_server_views(input: McpViewInput<'_>) -> Vec<McpServerView> {
    let statuses: HashMap<String, McpServerStatus> = input
        .runtime
        .map(McpSessionRuntime::statuses)
        .into_iter()
        .flatten()
        .map(|status| (status.id.clone(), status))
        .collect();
    let connections = input
        .runtime
        .map(McpSessionRuntime::connections)
        .unwrap_or_default();
    let saved = input
        .servers
        .iter()
        .map(|(id, raw)| match parse_session_config(raw.clone()) {
            Ok(config) => {
                let connection = connections.iter().find(|connection| connection.id() == id);
                server_view(id, &config, statuses.get(id), connection, &input)
            }
            Err(error) => unreadable(id, raw.get("url").is_some(), invalid_config_problem(&error)),
        });
    let mut views: Vec<McpServerView> = saved.collect();
    for (runtime, module) in input.modules {
        for connection in runtime.connections() {
            let (config, status) = (connection.config(), connection.status());
            let view = server_view(
                connection.id(),
                &config,
                Some(&status),
                Some(&connection),
                &input,
            );
            views.push(McpServerView {
                module: Some(module.clone()),
                ..view
            });
        }
    }
    views
}
