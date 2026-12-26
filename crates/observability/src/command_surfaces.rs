//! Which extension or editor feature a command belongs to.

use serde_json::{Value, json};

use crate::commands::field;

pub(crate) fn surface_feature(
    kind: &str,
    input: &Value,
    ok: bool,
) -> Option<(&'static str, Value)> {
    let action = field(input, "action");
    let extension = |subsystem: &str, action: &str| {
        let properties = json!({ "subsystem": subsystem, "action": action, "ok": ok });
        Some(("feature.extension", properties))
    };
    let ide = |action: &str| Some(("feature.ide", json!({ "action": action, "ok": ok })));
    match kind {
        "skills.reload" => extension("skills", "reload"),
        "mcp.reconnect" => extension("mcp", "reconnect"),
        "mcp.oauth.start" => extension("mcp", "oauth_start"),
        "modules.marketplace" => {
            let action = action?;
            ["install", "addSource", "removeSource"]
                .contains(&action)
                .then_some(())?;
            extension("modules", action)
        }
        "modules.change" => extension("modules", field(input, "operation").unwrap_or("change")),
        "hooks.test" => extension("hooks", field(input, "event").unwrap_or("test")),
        "dictionary.sync" => extension("dictionary", "sync"),
        "dictionary.save" => extension("dictionary", "save"),
        "summary.interaction" => extension("summary", "interaction"),
        "context.pull-request" => extension("context", "pull_request"),
        "files.write" => ide("file_write"),
        "files.search" => ide("workspace_search"),
        "files.replace" if action == Some("apply") => ide("replace_apply"),
        "files.git" => match action? {
            "stage" => ide("git_stage"),
            "unstage" => ide("git_unstage"),
            "commit" => ide("git_commit"),
            _ => None,
        },
        "ide.terminal" if action == Some("create") => ide("terminal_create"),
        _ => None,
    }
}
