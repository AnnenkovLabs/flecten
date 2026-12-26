//! What a call works on, in the words of an approval card.

use fl_base::json::{JsonObject, stringify};
use fl_base::utf16;
use fl_events::approval::{PermissionAction, PermissionRequest, PermissionRisk};
use serde_json::Value;

use super::paths::NamedPath;

fn first<'a>(args: &'a JsonObject, names: &[&str]) -> Option<&'a str> {
    let mut values = names.iter().filter_map(|name| args.get(*name));
    values.find(|value| !value.is_null())?.as_str()
}

/// The command, the paths or whatever else names the subject of a call.
pub(super) fn target(
    tool: &str,
    args: &JsonObject,
    action: PermissionAction,
    command: Option<&str>,
    paths: &[NamedPath],
) -> Option<String> {
    if tool == "chats"
        && let Some(chat) = first(args, &["title", "id", "operation"])
    {
        return Some(chat.to_owned());
    }
    if action == PermissionAction::Shell {
        let name = command.or_else(|| first(args, &["op"]));
        return match name {
            Some(name) => Some(name.to_owned()),
            None if tool == "batch_exec" => {
                Some(first(args, &["why"]).unwrap_or("batch_exec").to_owned())
            }
            None => None,
        };
    }
    if !paths.is_empty() {
        let names: Vec<&str> = paths.iter().map(|path| path.name.as_str()).collect();
        return Some(names.join(" → "));
    }
    let common = ["url", "query", "name", "id", "operation", "op"];
    let atlas = first(args, &["path", "board"]).filter(|_| tool == "atlas");
    atlas.or_else(|| first(args, &common)).map(str::to_owned)
}

/// Names the pull request. A merge also shows what it merges: only what decides it, because the
/// title is text of the model that a merge ignores.
pub(super) fn describe_github(request: &mut PermissionRequest, args: &JsonObject) {
    let Some(operation) = args.get("operation").and_then(Value::as_str) else {
        return;
    };
    let number = args.get("number").filter(|number| number.is_number());
    let number = number.map(stringify).unwrap_or_default();
    request.target = Some(if number.is_empty() {
        operation.to_owned()
    } else {
        format!("{operation} #{number}")
    });
    if operation == "merge" {
        let commit = first(args, &["headSha"]).unwrap_or("unknown");
        let method = first(args, &["method"]).unwrap_or("unknown");
        request.risks = vec![PermissionRisk {
            id: "github-merge".into(),
            label: "Merge pull request".into(),
            detail: format!("#{number} at commit {}, {method}", utf16::head(commit, 7)),
        }];
    }
}
