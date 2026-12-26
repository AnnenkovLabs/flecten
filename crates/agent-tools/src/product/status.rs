//! `flecten_status`: how Flecten is set up and what needs attention.

use std::sync::Arc;

use fl_base::Result;
use fl_base::json::stringify;
use fl_base::redact::redact;
use fl_events::ToolResult;
use fl_ports::{Tool, ToolContext};
use fl_proto::model_choice::ModelChoice;
use fl_proto::modules::ModuleState;
use serde::Deserialize;
use serde_json::{Value, json};

use super::app_info::{AppInfo, Settings, settings};
use crate::app_tool::{ok, tool};
use crate::host::AgentHost;

fn address(provider: &str, model: &str) -> Option<String> {
    if model.is_empty() {
        return None;
    }
    Some(if provider.is_empty() {
        model.to_owned()
    } else {
        format!("{provider}/{model}")
    })
}

fn chosen(choice: Option<&ModelChoice>) -> Option<String> {
    choice.and_then(|choice| address(&choice.provider, &choice.model))
}

fn problems(info: &AppInfo, modules: Option<&ModuleState>) -> Vec<String> {
    let mut problems = Vec::new();
    let fix = |text: String, page: &str| format!("- {text} Fix it in Settings, page \"{page}\".");
    if let Some(error) = info
        .config_error
        .as_deref()
        .filter(|error| !error.is_empty())
    {
        let text = format!("The settings file is invalid: {}.", redact(error));
        problems.push(fix(text, "general"));
    }
    if info.trust_required && !info.trust_accepted {
        problems.push(
            "- The project is not trusted yet, so its hooks, MCP servers and modules are off. The user accepts trust in the window."
                .to_owned(),
        );
    }
    if let Some(warning) = info
        .sandbox
        .warning
        .as_deref()
        .filter(|text| !text.is_empty())
    {
        problems.push(fix(format!("{warning}."), "permissions"));
    }
    if info.shell_checkpoints.state == "unavailable" {
        let reason = info.shell_checkpoints.reason.as_deref();
        problems.push(format!(
            "- Command snapshots are unavailable: {}.",
            reason.unwrap_or("unknown reason")
        ));
    }
    let active = info.providers.iter().find(|provider| provider.active);
    match active {
        Some(active) if !info.onboarding_required => {
            if !active.has_key() {
                let text = format!("Provider {} has no API key.", active.id);
                problems.push(fix(text, "providers"));
            }
        }
        _ => problems.push(fix("No model provider is set up.".to_owned(), "providers")),
    }
    for server in &info.mcp.servers {
        if server.state == "failed" || server.state == "degraded" {
            let detail = server.error.as_deref().or(server.last_error.as_deref());
            let text = format!(
                "Connector {} is {}: {}.",
                server.id,
                server.state,
                redact(detail.unwrap_or("no detail"))
            );
            problems.push(fix(text, "mcp"));
        }
    }
    if let Some(state) = modules {
        for error in &state.errors {
            let text = format!("A module failed to load: {}.", redact(&error.message));
            problems.push(fix(text, "modules"));
        }
        for module in &state.modules {
            if module.enabled && !module.trusted {
                let text = format!(
                    "Module {} waits for the user to trust this version.",
                    module.name
                );
                problems.push(fix(text, "modules"));
            }
        }
    }
    for diagnostic in info.skills.diagnostics.iter().take(5) {
        let text = format!("Skill problem: {}.", redact(&diagnostic.message));
        problems.push(fix(text, "skills"));
    }
    problems
}

fn roles(settings: &Settings, chat: &AppInfo) -> Vec<String> {
    let config = &settings.config;
    let reasoning = chat
        .reasoning
        .as_deref()
        .filter(|reasoning| !reasoning.is_empty())
        .map(|reasoning| format!(", reasoning {reasoning}"))
        .unwrap_or_default();
    let conversation = &config.conversation;
    let follows = |choice: &Option<ModelChoice>| {
        chosen(choice.as_ref()).unwrap_or_else(|| "follows the chat model".to_owned())
    };
    let mut roles = vec![
        format!("- this chat: {}/{}{reasoning}", chat.provider, chat.model),
        format!(
            "- default for new chats: {}/{}",
            config.provider, config.model
        ),
        if conversation.enabled {
            format!(
                "- Talker and Worker split: on, Talker {}, Worker {}",
                follows(&conversation.talker),
                follows(&conversation.worker)
            )
        } else {
            "- Talker and Worker split: off, one agent does everything".to_owned()
        },
    ];
    for (role, choice) in config.subagents.models.iter().flatten() {
        let named = chosen(Some(choice)).unwrap_or_else(|| "undefined".to_owned());
        roles.push(format!("- subagent {role}: {named}"));
    }
    let twin = config
        .twin
        .as_ref()
        .and_then(|twin| chosen(twin.model.as_ref()));
    let vision = config.vision.as_ref();
    let vision = vision.and_then(|choice| address(&choice.provider, &choice.model));
    let translation = config.translation.as_ref().filter(|choice| choice.enabled);
    let translation = translation.and_then(|choice| address(&choice.provider, &choice.model));
    let small = config.small_tasks.as_ref();
    let small = small.and_then(|choice| address(&choice.provider, &choice.model));
    for (name, named) in [
        ("Twin", twin),
        ("image understanding", vision),
        ("translation", translation),
        ("small tasks", small),
    ] {
        if let Some(named) = named {
            roles.push(format!("- {name}: {named}"));
        }
    }
    roles
}

fn platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

fn status_text(settings: &Settings, chat: &AppInfo, modules: Option<&ModuleState>) -> String {
    let Settings { config, info } = settings;
    let or_none = |lines: Vec<String>| {
        if lines.is_empty() {
            vec!["- none".to_owned()]
        } else {
            lines
        }
    };
    let trusted = if info.trust_accepted {
        "trusted"
    } else {
        "not trusted"
    };
    let project = match info.project_root.as_deref().filter(|root| !root.is_empty()) {
        Some(root) => {
            let branch = if info.branch.is_empty() {
                String::new()
            } else {
                format!(", branch {}", info.branch)
            };
            format!("- {root}{branch}, {trusted}")
        }
        None => "- no project: this chat has no folder".to_owned(),
    };
    let sandbox = if !info.sandbox.enabled {
        "off".to_owned()
    } else if info.sandbox.available {
        format!("on ({})", info.sandbox.kind)
    } else {
        "unavailable".to_owned()
    };
    let network = if config.sandbox.allow_network {
        "allowed"
    } else {
        "blocked"
    };
    let providers = info
        .providers
        .iter()
        .filter(|provider| provider.usable())
        .map(|provider| {
            format!(
                "- {} ({}): key source {}, {} models",
                provider.id,
                provider.name,
                provider.key_source,
                provider.models.len()
            )
        })
        .collect();
    let servers = info
        .mcp
        .servers
        .iter()
        .map(|server| format!("- {}: {}, {} tools", server.id, server.state, server.tools))
        .collect();
    let modules_listed = modules
        .iter()
        .flat_map(|state| &state.modules)
        .map(|module| {
            format!(
                "- {}: {}, {}",
                module.name,
                if module.enabled { "on" } else { "off" },
                if module.trusted {
                    "trusted"
                } else {
                    "not trusted"
                }
            )
        })
        .collect();
    let budgets = serde_json::to_value(&config.budgets).unwrap_or_default();
    let budgets: Vec<_> = budgets
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, value)| format!("{name} {}", stringify(value)))
        .collect();
    let budgets = budgets.join(", ");
    let mut problems = problems(info, modules);
    if problems.is_empty() {
        problems.push("Nothing is misconfigured.".to_owned());
    }

    let mut lines = vec![
        format!("# Flecten {} on {}", env!("CARGO_PKG_VERSION"), platform()),
        "## Project".to_owned(),
        project,
        "## Access".to_owned(),
        format!("- mode: {}", info.access_mode),
        format!("- sandbox: {sandbox}, network in sandbox {network}"),
        "## Models".to_owned(),
    ];
    lines.extend(roles(settings, chat));
    lines.push("## Connected providers".to_owned());
    lines.extend(or_none(providers));
    lines.push("## Connectors (MCP)".to_owned());
    lines.extend(or_none(servers));
    lines.push("## Modules".to_owned());
    lines.extend(or_none(modules_listed));
    lines.extend([
        "## Limits".to_owned(),
        format!(
            "- context window {}, reply limit {} tokens",
            chat.context_window, chat.max_output_tokens
        ),
        format!(
            "- chats running at once: {}",
            config.sessions.max_concurrent
        ),
        format!("- command timeout {} ms", config.tools.bash_timeout_ms),
        format!(
            "- budgets: {}",
            if budgets.is_empty() {
                "none set"
            } else {
                &budgets
            }
        ),
        "## Needs attention".to_owned(),
    ]);
    lines.extend(problems);
    lines.join("\n")
}

#[derive(Deserialize)]
struct Nothing {}

async fn status(host: Arc<AgentHost>, _: Nothing, context: ToolContext) -> Result<ToolResult> {
    let settings = settings(&host).await?;
    let session = json!({"sessionId": context.owner_session()});
    // A chat that is not loaded has no state of its own; the app's defaults stand in.
    let (chat, modules) = tokio::join!(
        host.read::<AppInfo>("status", session, "info"),
        host.read::<ModuleState>("modules.list", Value::Null, "moduleState"),
    );
    let chat = chat.ok();
    let text = status_text(
        &settings,
        chat.as_ref().unwrap_or(&settings.info),
        modules.ok().as_ref(),
    );
    ok(text)
}

pub(super) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(host, fl_base::schema!("tools/flecten_status.json"), status)?
            .reads()
            .shared(),
    ])
}
