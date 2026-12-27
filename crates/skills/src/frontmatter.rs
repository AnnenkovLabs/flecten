//! Reads the frontmatter of a `SKILL.md` and checks its fields.

use fl_base::{json, strings, utf16};
use serde_json::{Map, Value};

/// Splits the frontmatter from the body.
pub(crate) fn split(text: &str) -> Option<(&str, &str)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let rest = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))?;
    rest.match_indices('\n').find_map(|(index, _)| {
        let after = rest[index + 1..].strip_prefix("---")?;
        let body = if after.is_empty() {
            after
        } else {
            after
                .strip_prefix('\n')
                .or_else(|| after.strip_prefix("\r\n"))?
        };
        let front = &rest[..index];
        Some((front.strip_suffix('\r').unwrap_or(front), body))
    })
}

fn scalar(value: &str) -> String {
    let trimmed = strings::trim(value);
    if trimmed.len() >= 2
        && trimmed.starts_with('"')
        && trimmed.ends_with('"')
        && let Ok(Value::String(text)) = serde_json::from_str::<Value>(trimmed)
    {
        return text;
    }
    if trimmed.starts_with('\'') && trimmed.ends_with('\'') {
        let inner = trimmed
            .get(1..trimmed.len().saturating_sub(1))
            .unwrap_or_default();
        return inner.replace("''", "'");
    }
    trimmed.to_owned()
}

/// Reads `key: value` lines of frontmatter that is not valid YAML, as with a colon in a sentence.
pub(crate) fn lenient(source: &str) -> Value {
    let mut fields = Map::new();
    let mut lines = source.lines().peekable();
    while let Some(line) = lines.next() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let is_key = !key.is_empty()
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !is_key {
            continue;
        }
        let mut value = rest.trim_start_matches(strings::is_space).to_owned();
        if value == "|" || value == ">" {
            let mut block = Vec::new();
            while let Some(next) = lines.next_if(|next| next.starts_with(strings::is_space)) {
                block.push(strings::trim(next));
            }
            value = block.join(if value == "|" { "\n" } else { " " });
        }
        if !value.is_empty() {
            fields.insert(key.to_owned(), Value::String(scalar(&value)));
        }
    }
    Value::Object(fields)
}

#[derive(Default)]
pub(crate) struct Frontmatter {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) compatibility: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) argument_hint: Option<String>,
    /// The entries of `allowed-tools`, as one line.
    pub(crate) allowed_tools: Option<String>,
    /// Only the user may start it, with `/name`.
    pub(crate) user_only: bool,
}

/// An optional field that only informs: a form that cannot be shown is left out, and the skill
/// stays. A list is shown in brackets, as `argument-hint: [issue]` means.
fn informative(value: Option<&Value>, max: usize) -> Option<String> {
    let word = |value: &Value| match value {
        Value::String(text) => Some(strings::trim(text).to_owned()),
        Value::Number(number) => Some(json::js_number(number.as_f64().unwrap_or_default())),
        _ => None,
    };
    let text = match value? {
        Value::Array(items) => {
            let items: Vec<_> = items.iter().filter_map(word).collect();
            format!("[{}]", items.join(", "))
        }
        value => word(value)?,
    };
    Some(utf16::head(&text, max).to_owned()).filter(|text| !text.is_empty())
}

/// The type of a value as the message about a wrong one names it.
fn kind(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

fn expected(what: &str, value: Option<&Value>) -> String {
    format!("Invalid input: expected {what}, received {}", kind(value))
}

struct Checker<'a> {
    fields: &'a Map<String, Value>,
    issues: Vec<(String, String)>,
}

impl Checker<'_> {
    fn bounded(&mut self, key: &'static str, text: &str, max: usize) -> Option<String> {
        let text = strings::trim(text);
        if text.is_empty() {
            let message = "Too small: expected string to have >=1 characters";
            self.issues.push((key.into(), message.into()));
        } else if text.chars().count() > max {
            let message = format!("Too big: expected string to have <={max} characters");
            self.issues.push((key.into(), message));
        } else {
            return Some(text.to_owned());
        }
        None
    }

    fn required(&mut self, key: &'static str, max: usize) -> String {
        let text = match self.fields.get(key) {
            Some(Value::String(text)) => self.bounded(key, text, max),
            other => {
                self.issues.push((key.into(), expected("string", other)));
                None
            }
        };
        text.unwrap_or_default()
    }

    /// `allowed-tools` is a line or a list. Another form is refused: without it the skill would
    /// have no limit.
    fn tools(&mut self) -> Option<String> {
        let key = "allowed-tools";
        let text = match self.fields.get(key)? {
            Value::String(text) => text.clone(),
            Value::Array(items) if items.iter().all(Value::is_string) => {
                let items: Vec<_> = items.iter().filter_map(Value::as_str).collect();
                items.join(",")
            }
            other => {
                let message = expected("string or list of strings", Some(other));
                self.issues.push((key.into(), message));
                return None;
            }
        };
        Some(text).filter(|text| !strings::trim(text).is_empty())
    }
}

pub(crate) fn check(raw: &Value) -> Result<Frontmatter, Vec<(String, String)>> {
    let Value::Object(fields) = raw else {
        return Err(vec![("(root)".into(), expected("object", Some(raw)))]);
    };
    let mut checker = Checker {
        fields,
        issues: Vec::new(),
    };
    let mut front = Frontmatter {
        name: checker.required("name", 256),
        ..Frontmatter::default()
    };
    if front.name.chars().any(|c| c.is_ascii_control()) {
        checker.issues.push((
            "name".into(),
            "name cannot contain control characters".into(),
        ));
    }
    // A long one is shortened in the catalog and warned about, so it needs no limit here.
    front.description = checker.required("description", usize::MAX);
    front.compatibility = informative(fields.get("compatibility"), 500);
    let metadata = fields.get("metadata").and_then(|data| data.get("version"));
    front.version = informative(fields.get("version").or(metadata), 64);
    front.argument_hint = informative(fields.get("argument-hint"), 256);
    front.allowed_tools = checker.tools();
    // The lenient reading gives the word as text.
    front.user_only = fields
        .get("disable-model-invocation")
        .is_some_and(|value| *value == Value::Bool(true) || value == "true");
    if checker.issues.is_empty() {
        Ok(front)
    } else {
        Err(checker.issues)
    }
}
