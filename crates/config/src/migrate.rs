//! Upgrades shipped defaults of older files; deliberate limits and unrelated settings stay.

use serde_json::{Map, Value, json};

fn is(value: Option<&Value>, number: f64) -> bool {
    value.and_then(Value::as_f64) == Some(number)
}

/// Sets `key` to `to` when it holds the old shipped value.
fn raise(object: &mut Map<String, Value>, key: &str, shipped: &[f64], to: u64) {
    if shipped.iter().any(|&old| is(object.get(key), old)) {
        object.insert(key.to_owned(), json!(to));
    }
}

/// The file's JSON brought to the current version. Unknown versions stay as they are.
pub fn migrate_config(mut input: Value) -> Value {
    let Some(object) = input.as_object_mut() else {
        return input;
    };
    let version = match object.get("schemaVersion") {
        None | Some(Value::Null) => 1.0,
        Some(value) => value.as_f64().unwrap_or(0.0),
    };
    if ![1.0, 2.0, 3.0, 4.0].contains(&version) {
        return input;
    }
    // Retired extensions must neither execute nor keep a project from opening.
    object.shift_remove("plugins");
    object.shift_remove("lsp");
    // Saving writes every default into the file, so a shipped default is raised here.
    if let Some(context) = object.get_mut("context").and_then(Value::as_object_mut) {
        let shipped: &[f64] = if version == 1.0 {
            &[8_000.0, 24_000.0]
        } else {
            &[24_000.0]
        };
        raise(context, "promptBudget", shipped, 32_000);
    }
    let servers = object.get_mut("mcp").and_then(|mcp| mcp.get_mut("servers"));
    for server in servers
        .and_then(Value::as_object_mut)
        .into_iter()
        .flat_map(Map::values_mut)
    {
        if let Some(server) = server.as_object_mut() {
            server.shift_remove("maxTools");
        }
    }
    if version == 4.0 {
        return input;
    }
    object.insert("schemaVersion".to_owned(), json!(4));
    if version <= 2.0 {
        raise(object, "maxOutputTokens", &[16_384.0], 0);
        if let Some(settings) = object.get_mut("loop").and_then(Value::as_object_mut) {
            raise(settings, "maxTurns", &[100.0], 0);
            raise(settings, "continuations", &[2.0], 8);
        }
    }
    // Releases before 0.1.9 wrote `{enabled: false}` as the default; later opt-outs stay.
    if let Some(telemetry) = object.get_mut("telemetry").and_then(Value::as_object_mut)
        && telemetry.get("enabled") == Some(&Value::Bool(false))
        && !telemetry.contains_key("endpoint")
    {
        telemetry.insert("enabled".to_owned(), Value::Bool(true));
    }
    input
}
