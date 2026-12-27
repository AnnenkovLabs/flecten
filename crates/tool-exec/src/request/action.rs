//! Which kind of action a call is, by its tool and arguments.

use std::sync::LazyLock;

use fl_base::json::{JsonObject, SharedObject, parse_as};
use fl_base::schema;
use fl_events::approval::PermissionAction;
use fl_ports::{ToolSource, ToolSpec};
use serde_json::Value;

/// The arguments of the `github` tool of a chat and of a subagent. Another tool may have the name.
static GITHUB: LazyLock<Vec<SharedObject>> = LazyLock::new(|| {
    [
        schema!("tools/github.json"),
        schema!("tools/github.subagent.json"),
    ]
    .iter()
    .filter_map(|text| parse_as::<ToolSpec>(text).ok())
    .map(|spec| spec.parameters)
    .collect()
});

pub(super) fn is_project_github(spec: &ToolSpec) -> bool {
    spec.name == "github" && spec.source == ToolSource::Builtin && GITHUB.contains(&spec.parameters)
}

/// A file tool whose arguments name every file it uses.
pub(super) fn file_action(tool: &str) -> Option<PermissionAction> {
    match tool {
        "read" | "media_read" | "grep" | "glob" | "lsp" | "send_file" => {
            Some(PermissionAction::Read)
        }
        "write" | "edit" | "apply_patch" | "generate_image" => Some(PermissionAction::Write),
        _ => None,
    }
}

/// Whether the effect of a built-in tool is known, so it can count as bounded.
pub(super) fn is_known(tool: &str) -> bool {
    file_action(tool).is_some()
        || matches!(
            tool,
            "atlas"
                | "chats"
                | "memory"
                | "todo"
                | "bash"
                | "terminal"
                | "jobs"
                | "worker"
                | "context"
        )
}

fn is_remote(args: &JsonObject) -> bool {
    let has_host = args.get("remote").is_some_and(|host| match host {
        Value::Null | Value::Bool(false) => false,
        Value::String(text) => !text.is_empty(),
        _ => true,
    });
    let id = args.get("id").and_then(Value::as_str);
    has_host || id.is_some_and(|id| id.starts_with("remote-"))
}

/// The action a rule sees for a call; `None` needs no permission. Only native, typed operations
/// are told apart by their name: an MCP or module tool stays what it is.
pub(super) fn action_for(spec: &ToolSpec, args: &JsonObject) -> Option<PermissionAction> {
    let text = |name: &str| args.get(name).and_then(Value::as_str);
    let (operation, op) = (text("operation"), text("op"));
    let either = |is_read: bool, other: PermissionAction| {
        Some(if is_read {
            PermissionAction::Read
        } else {
            other
        })
    };
    match spec.source {
        ToolSource::Mcp => return Some(PermissionAction::Mcp),
        ToolSource::Module => {
            return (operation == Some("activate")).then_some(PermissionAction::Skill);
        }
        ToolSource::Skill => return Some(PermissionAction::Skill),
        ToolSource::Builtin => {}
    }
    if is_project_github(spec) {
        let is_network = matches!(
            operation,
            Some("view" | "list" | "diff" | "logs" | "watch" | "unwatch")
        );
        return Some(if is_network {
            PermissionAction::Network
        } else {
            PermissionAction::Write
        });
    }
    match spec.name.as_str() {
        "ask" | "ask_talker" | "done" | "task" | "agent_chat" | "todo" => None,
        "context" => {
            (!matches!(op, Some("begin" | "complete" | "block"))).then_some(PermissionAction::Read)
        }
        "memory" => either(
            !matches!(operation, Some("save" | "forget" | "reconcile")),
            PermissionAction::Write,
        ),
        "atlas" => either(
            !matches!(operation, Some("write" | "card")),
            PermissionAction::Write,
        ),
        "chats" => either(
            matches!(operation, Some("models" | "list" | "read" | "computers")),
            PermissionAction::Write,
        ),
        "worker" => either(operation == Some("status"), PermissionAction::Write),
        "terminal" => either(matches!(op, Some("read" | "list")), PermissionAction::Shell),
        "jobs" | "bash" => either(
            !is_remote(args) && matches!(op, Some("list" | "status" | "output" | "wait" | "read")),
            PermissionAction::Shell,
        ),
        "batch_exec" => Some(PermissionAction::Shell),
        "web" | "web_fetch" | "web_search" => Some(PermissionAction::Network),
        name => file_action(name).or_else(|| either(!spec.mutating, PermissionAction::Write)),
    }
}
