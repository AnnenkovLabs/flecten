//! The JSON shapes in which programs list their servers.

use fl_proto::mcp::McpDraft;
use indexmap::IndexMap;
use jsonc_parser::ParseOptions;
use serde_json::{Map, Value};

use super::server_json::registry_drafts;
use super::source::{DraftContext, ServerSource, server_draft};

fn read_jsonc(text: &str) -> Option<Value> {
    let options = ParseOptions {
        allow_comments: true,
        allow_trailing_commas: true,
        allow_loose_object_property_names: false,
        allow_missing_commas: false,
        allow_single_quoted_strings: false,
        allow_hexadecimal_numbers: false,
        allow_unary_plus_numbers: false,
        allow_bare_decimal_point_numbers: false,
        allow_non_finite_numbers: false,
        allow_extended_string_escapes: false,
    };
    jsonc_parser::parse_to_serde_value(text, &options).ok()
}

/// A JSON object with comments, also when its outer braces were left out.
pub(crate) fn parse_json(text: &str) -> Option<Map<String, Value>> {
    [text.to_owned(), format!("{{{text}}}")]
        .iter()
        .find_map(|source| match read_jsonc(source) {
            Some(Value::Object(object)) if !object.is_empty() => Some(object),
            _ => None,
        })
}

/// A string, number, boolean or null as text.
fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::Null => Some(String::new()),
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(if number.is_i64() || number.is_u64() {
            number.to_string()
        } else {
            number.as_f64().unwrap_or_default().to_string()
        }),
        Value::Array(_) | Value::Object(_) => None,
    }
}

/// An optional field whose wrong type spoils the whole entry.
fn strict<T>(
    object: &Map<String, Value>,
    key: &str,
    read: impl Fn(&Value) -> Option<T>,
) -> Result<Option<T>, ()> {
    object
        .get(key)
        .map(|value| read(value).ok_or(()))
        .transpose()
}

fn list(value: &Value) -> Option<Vec<String>> {
    value.as_array()?.iter().map(scalar).collect()
}

fn record(value: &Value) -> Option<IndexMap<String, String>> {
    let object = value.as_object()?.iter();
    object
        .map(|(key, value)| Some((key.clone(), scalar(value)?)))
        .collect()
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn entry_source(
    object: &Map<String, Value>,
    name: Option<&str>,
    context: &DraftContext<'_>,
) -> Result<Option<ServerSource>, ()> {
    let lax = |key: &str| object.get(key).and_then(text);
    let flag = |key: &str| object.get(key).and_then(Value::as_bool);
    let url = strict(object, "url", text)?;
    let server_url = strict(object, "serverUrl", text)?;
    let http_url = strict(object, "httpUrl", text)?;
    let mut args = strict(object, "args", list)?;
    let mut env = strict(object, "env", record)?;
    let headers = strict(object, "headers", record)?;
    let command = match object.get("command") {
        None => None,
        Some(Value::String(command)) => Some(command.clone()),
        // Zed once nested the program in an object.
        Some(Value::Object(launch)) => {
            let path = launch.get("path").and_then(text).ok_or(())?;
            let nested_args = strict(launch, "args", list)?;
            let nested_env = strict(launch, "env", record)?;
            args = args.or(nested_args);
            env = env.or(nested_env);
            Some(path)
        }
        Some(_) => return Err(()),
    };
    if context.skip_disabled && (flag("disabled") == Some(true) || flag("enabled") == Some(false)) {
        return Ok(None);
    }
    Ok(Some(ServerSource {
        name: name.map(str::to_owned).or_else(|| lax("name")),
        description: lax("description"),
        url: url.or(server_url).or(http_url),
        headers: headers.unwrap_or_default(),
        command,
        args: args.unwrap_or_default(),
        env: env.unwrap_or_default(),
        cwd: lax("cwd"),
        ..ServerSource::default()
    }))
}

fn entry_draft(
    value: &Value,
    name: Option<&str>,
    inputs: Option<&Value>,
    context: &mut DraftContext<'_>,
) -> Vec<McpDraft> {
    let Some(object) = value.as_object() else {
        return Vec::new();
    };
    let Ok(Some(mut source)) = entry_source(object, name, context) else {
        return Vec::new();
    };
    source.inputs = inputs.cloned();
    server_draft(source, context).into_iter().collect()
}

/// Drafts of a `name -> server` map.
pub(crate) fn map_drafts(
    map: Option<&Value>,
    inputs: Option<&Value>,
    context: &mut DraftContext<'_>,
) -> Vec<McpDraft> {
    let Some(map) = map.and_then(Value::as_object) else {
        return Vec::new();
    };
    map.iter()
        .flat_map(|(name, value)| entry_draft(value, Some(name), inputs, context))
        .collect()
}

/// Drafts of any of the known JSON shapes. `name` is used when a lone server has none.
pub(crate) fn config_drafts(
    value: &Map<String, Value>,
    context: &mut DraftContext<'_>,
    name: Option<&str>,
) -> Vec<McpDraft> {
    let inputs = value.get("inputs");
    for key in ["mcpServers", "servers", "context_servers"] {
        if let Some(map) = value.get(key).filter(|map| map.is_object()) {
            return map_drafts(Some(map), inputs, context);
        }
    }
    let mcp = value.get("mcp");
    if let Some(nested) = mcp
        .and_then(|mcp| mcp.get("servers"))
        .filter(|map| map.is_object())
    {
        return map_drafts(Some(nested), mcp.and_then(|mcp| mcp.get("inputs")), context);
    }
    let is_list = |key: &str| value.get(key).is_some_and(Value::is_array);
    let whole = Value::Object(value.clone());
    if is_list("packages") || is_list("remotes") {
        return registry_drafts(&whole, context.which);
    }
    if ["command", "url", "serverUrl", "httpUrl"]
        .iter()
        .any(|key| value.contains_key(*key))
    {
        let mut lone = value.clone();
        if !lone.get("name").is_some_and(Value::is_string) {
            match name {
                Some(name) => lone.insert("name".into(), name.into()),
                None => lone.remove("name"),
            };
        }
        return entry_draft(&Value::Object(lone), None, inputs, context);
    }
    map_drafts(Some(&whole), inputs, context)
}
