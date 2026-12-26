//! What a manifest has to look like before anything reads it.

use fl_base::utf16;
use serde_json::{Map, Value};

const TEXT: usize = 2_000;

type Check = std::result::Result<(), String>;

fn text(value: &Value, at: &str, limit: usize) -> Check {
    match value.as_str() {
        Some(found) if utf16::len(found) <= limit => Ok(()),
        _ => Err(format!(
            "{at} expected a string of at most {limit} characters"
        )),
    }
}

fn any_text(value: &Value, at: &str) -> Check {
    value
        .is_string()
        .then_some(())
        .ok_or(format!("{at} expected a string"))
}

fn optional(map: &Map<String, Value>, key: &str, check: impl Fn(&Value, &str) -> Check) -> Check {
    map.get(key).map_or(Ok(()), |value| check(value, key))
}

fn object(value: &Value, at: &str, inner: impl Fn(&Map<String, Value>) -> Check) -> Check {
    let map = value
        .as_object()
        .ok_or(format!("{at} expected an object"))?;
    inner(map).map_err(|error| format!("{at}.{error}"))
}

fn array(value: &Value, at: &str, item: impl Fn(&Value, &str) -> Check) -> Check {
    let list = value.as_array().ok_or(format!("{at} expected an array"))?;
    list.iter()
        .enumerate()
        .try_for_each(|(index, value)| item(value, &format!("{at}.{index}")))
}

fn texts(value: &Value, at: &str) -> Check {
    array(value, at, any_text)
}

fn record(value: &Value, at: &str) -> Check {
    object(value, at, |map| {
        map.iter()
            .try_for_each(|(key, value)| text(value, key, TEXT))
    })
}

fn short(value: &Value, at: &str) -> Check {
    text(value, at, TEXT)
}

fn action(value: &Value, at: &str) -> Check {
    object(value, at, |map| {
        optional(map, "default_popup", short)?;
        optional(map, "default_icon", |value, at| {
            if value.is_string() {
                short(value, at)
            } else {
                record(value, at)
            }
        })
    })
}

fn gecko(value: &Value, at: &str) -> Check {
    object(value, at, |map| {
        optional(map, "gecko", |value, at| {
            object(value, at, |map| optional(map, "id", short))
        })
    })
}

/// Names the path of the field and what was expected.
pub(crate) fn check(value: &Value) -> Check {
    let all = |map: &Map<String, Value>| -> Check {
        if !matches!(map.get("manifest_version").and_then(Value::as_f64), Some(v) if v == 2.0 || v == 3.0)
        {
            return Err("manifest_version expected 2 or 3".into());
        }
        for key in ["name", "version"] {
            short(map.get(key).unwrap_or(&Value::Null), key)?;
        }
        for key in ["description", "default_locale", "options_page"] {
            optional(map, key, short)?;
        }
        optional(map, "permissions", |value, at| {
            array(value, at, |_, _| Ok(()))
        })?;
        optional(map, "host_permissions", texts)?;
        optional(map, "content_scripts", |value, at| {
            array(value, at, |script, at| {
                object(script, at, |map| optional(map, "matches", texts))
            })
        })?;
        for key in ["action", "browser_action", "page_action"] {
            optional(map, key, action)?;
        }
        optional(map, "options_ui", |value, at| {
            object(value, at, |map| optional(map, "page", short))
        })?;
        optional(map, "icons", record)?;
        optional(map, "background", |value, at| {
            object(value, at, |map| {
                optional(map, "service_worker", short)?;
                optional(map, "scripts", texts)
            })
        })?;
        optional(map, "browser_specific_settings", gecko)?;
        optional(map, "applications", gecko)
    };
    value
        .as_object()
        .ok_or("expected an object".to_string())
        .and_then(all)
}
