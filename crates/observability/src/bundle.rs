//! The diagnostics bundle a person can send: shapes and hosts, never values.

use std::path::{MAIN_SEPARATOR, Path};

use fl_base::paths::home_dir;
use fl_base::redact::redact;
use fl_base::time::{iso, now_ms};
use serde_json::{Map, Value, json};

use crate::error_info::describe_error_value;

const MAX_SHAPE_DEPTH: usize = 4;
const MAX_SHAPE_KEYS: usize = 40;
const MAX_ERRORS: usize = 20;

/// Facts a bundle is built from.
pub struct DiagnosticsInput<'a> {
    pub version: &'a str,
    pub commit: &'a str,
    /// Name and path of the folders worth knowing.
    pub paths: Vec<(String, String)>,
    pub providers: Vec<Value>,
    pub recent_errors: &'a [Value],
    pub config: &'a Value,
    /// Epoch milliseconds; `None` is now.
    pub now_ms: Option<i64>,
    pub platform: Option<&'a str>,
}

fn optional_text(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str().filter(|text| !text.is_empty())?;
    Some(redact(text).into_owned())
}

fn provider_host(value: Option<&Value>) -> Option<String> {
    let url = url::Url::parse(value?.as_str()?).ok()?;
    Some(match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_owned(),
        _ => String::new(),
    })
}

fn summarize_provider(provider: &Value, index: usize) -> Value {
    let name = optional_text(provider.get("name"))
        .or_else(|| optional_text(provider.get("id")))
        .unwrap_or_else(|| format!("provider-{}", index + 1));
    let mut summary = Map::new();
    summary.insert("name".to_owned(), name.into());
    let fields = [
        ("protocol", optional_text(provider.get("protocol"))),
        ("host", provider_host(provider.get("baseUrl"))),
        ("apiKeyEnv", optional_text(provider.get("apiKeyEnv"))),
    ];
    for (key, value) in fields {
        if let Some(value) = value {
            summary.insert(key.to_owned(), value.into());
        }
    }
    Value::Object(summary)
}

fn sanitize_path(value: &str, home: &Path) -> String {
    let safe = redact(value).into_owned();
    let home = home.to_string_lossy();
    if home.len() <= 1 {
        return safe;
    }
    let prefix = if home.ends_with(MAIN_SEPARATOR) {
        home.to_string()
    } else {
        format!("{home}{MAIN_SEPARATOR}")
    };
    if safe == home {
        "~".to_owned()
    } else if safe.starts_with(&prefix) {
        format!("~{}", &safe[home.len()..])
    } else {
        safe
    }
}

/// Types, lengths and key names of a value, four levels deep.
pub fn describe_config_shape(value: &Value) -> Value {
    shape(value, 0)
}

fn shape(value: &Value, depth: usize) -> Value {
    match value {
        Value::Null => json!({ "type": "null" }),
        Value::Array(items) => {
            let mut node = json!({ "type": "array", "length": items.len() });
            if let Some(first) = items.first().filter(|_| depth < MAX_SHAPE_DEPTH) {
                node["items"] = shape(first, depth + 1);
            }
            node
        }
        Value::Object(fields) => {
            let mut node = json!({ "type": "object" });
            if depth >= MAX_SHAPE_DEPTH {
                return node;
            }
            let mut keys: Vec<&String> = fields.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            keys.truncate(MAX_SHAPE_KEYS);
            if !keys.is_empty() {
                let children: Map<String, Value> = keys
                    .into_iter()
                    .map(|key| (redact(key).into_owned(), shape(&fields[key], depth + 1)))
                    .collect();
                node["keys"] = Value::Object(children);
            }
            node
        }
        Value::Bool(_) => json!({ "type": "boolean" }),
        Value::Number(_) => json!({ "type": "number" }),
        Value::String(_) => json!({ "type": "string" }),
    }
}

/// The bundle, schema version 1.
pub fn build_diagnostics_bundle(input: DiagnosticsInput<'_>) -> Value {
    let home = home_dir();
    let paths: Map<String, Value> = input
        .paths
        .iter()
        .map(|(name, path)| (redact(name).into_owned(), sanitize_path(path, &home).into()))
        .collect();
    let skip = input.recent_errors.len().saturating_sub(MAX_ERRORS);
    let errors: Vec<_> = input.recent_errors[skip..]
        .iter()
        .map(describe_error_value)
        .collect();
    let providers: Vec<Value> = input
        .providers
        .iter()
        .enumerate()
        .map(|(index, provider)| summarize_provider(provider, index))
        .collect();
    json!({
        "schemaVersion": 1,
        "createdAt": iso(input.now_ms.unwrap_or_else(now_ms)),
        "app": {
            "version": redact(input.version),
            "commit": redact(input.commit),
            "platform": redact(input.platform.unwrap_or(crate::platform_name())),
        },
        "paths": paths,
        "providers": providers,
        "recentErrors": errors,
        "configShape": describe_config_shape(input.config),
    })
}
