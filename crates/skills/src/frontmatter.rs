//! Reads the frontmatter of a `SKILL.md` and checks its fields.

use fl_base::{json, strings};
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
    pub(crate) metadata_version: Option<String>,
    pub(crate) allowed_tools: Option<String>,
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

    fn optional(&mut self, key: &'static str, max: usize) -> Option<String> {
        match self.fields.get(key)? {
            Value::String(text) => self.bounded(key, text, max),
            other => {
                self.issues
                    .push((key.into(), expected("string", Some(other))));
                None
            }
        }
    }

    fn required(&mut self, key: &'static str, max: usize) -> String {
        if !self.fields.contains_key(key) {
            self.issues.push((key.into(), expected("string", None)));
        }
        self.optional(key, max).unwrap_or_default()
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
    front.description = checker.required("description", 4096);
    checker.optional("license", usize::MAX);
    front.compatibility = checker.optional("compatibility", 500);
    front.version = match fields.get("version") {
        None => None,
        Some(Value::String(text)) => checker.bounded("version", text, 64),
        Some(Value::Number(number)) => {
            let text = json::js_number(number.as_f64().unwrap_or_default());
            checker.bounded("version", &text, 64)
        }
        Some(_) => {
            checker
                .issues
                .push(("version".into(), "Invalid input".into()));
            None
        }
    };
    front.argument_hint = checker.optional("argument-hint", 256);
    match fields.get("metadata") {
        None => {}
        Some(Value::Object(map)) => {
            for (key, value) in map {
                if !value.is_string() {
                    let message = expected("string", Some(value));
                    checker.issues.push((format!("metadata.{key}"), message));
                }
            }
            front.metadata_version = map
                .get("version")
                .and_then(Value::as_str)
                .map(str::to_owned);
        }
        other => {
            let message = expected("record", other);
            checker.issues.push(("metadata".into(), message));
        }
    }
    front.allowed_tools = checker.optional("allowed-tools", usize::MAX);
    if checker.issues.is_empty() {
        Ok(front)
    } else {
        Err(checker.issues)
    }
}
