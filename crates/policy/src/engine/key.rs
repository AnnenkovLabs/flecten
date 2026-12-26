//! Hashes that bind a grant to one exact request and to the rules it was given under.

use std::path::Path;

use fl_base::hash::sha256_hex;
use fl_base::json::{JsonObject, stringify};
use fl_base::strings::locale_compare;
use fl_events::approval::{PermissionPolicy, PermissionRequest, PermissionRule};
use fl_ports::permission_path;
use serde_json::{Value, json};

/// Names an entire prepared operation: its content, folder and every resource.
pub fn permission_request_key(request: &PermissionRequest) -> String {
    let cwd = Path::new(&request.cwd);
    let path = |path: &str| permission_path(path, cwd).to_string_lossy().into_owned();
    let one = request.path.iter().filter(|path| !path.is_empty());
    let paths = request
        .paths
        .iter()
        .chain(one)
        .map(|name| path(name))
        .collect();
    let risks = request.risks.iter().map(|risk| risk.id.clone()).collect();
    hash(json!({
        "action": request.action,
        "humanOnly": request.human_only,
        "tool": request.tool,
        "actor": request.actor.as_deref().unwrap_or_default(),
        "cwd": path(&request.cwd),
        "paths": sorted(paths, true),
        "target": request.target.as_deref().unwrap_or_default(),
        "arguments": request.args.clone().unwrap_or_default(),
        "risks": sorted(risks, false),
    }))
}

/// Names a set of rules, with the policy they stand on and the time they are valid for.
pub fn permission_policy_key(
    rules: &[PermissionRule],
    destructive: PermissionPolicy,
    parent: Option<&str>,
    epoch: Option<&str>,
) -> String {
    let mut policy = json!({ "rules": rules, "destructive": destructive });
    for (name, value) in [("parent", parent), ("epoch", epoch)] {
        if let Some(value) = value {
            policy[name] = value.into();
        }
    }
    hash(policy)
}

/// What a saved grant is called in the settings.
pub fn grant_label(request: &PermissionRequest) -> String {
    let target = request.target.as_deref().or(request.path.as_deref());
    format!(
        "{}: {}\n{}",
        request.tool,
        target.unwrap_or(request.action.as_str()),
        request.cwd
    )
}

/// In the order of UTF-16 units, as older versions sorted them.
fn sorted(mut names: Vec<String>, unique: bool) -> Vec<String> {
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    if unique {
        names.dedup();
    }
    names
}

fn hash(value: Value) -> String {
    sha256_hex(stringify(&canonical(value)).as_bytes())
}

/// The same value with the keys of every object in order.
fn canonical(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        Value::Object(fields) => {
            let mut fields: Vec<_> = fields.into_iter().collect();
            fields.sort_by(|(a, _), (b, _)| locale_compare(a, b));
            let fields = fields
                .into_iter()
                .map(|(key, value)| (key, canonical(value)));
            Value::Object(fields.collect::<JsonObject>())
        }
        plain => plain,
    }
}
