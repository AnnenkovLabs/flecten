//! Mends the arguments of a tool call that are wrong in known ways, or says how to send them.

mod aliases;
mod coerce;
mod schema;

use fl_base::json::{JsonObject, parse_tool_args, unwrap_tool_object};
use fl_ports::{ArgumentIssue, ArgumentStep, ToolSource, ToolSpec};
use serde_json::Value;

pub use aliases::resolve_tool_alias;

use aliases::primary_field;
use schema::{apply_aliases, apply_path_links, drop_unknown, note, strip_optional_nulls};

/// Arguments after repair. With a `correction` they still do not fit and the model is told why.
#[derive(Debug, Clone, PartialEq)]
pub struct RepairedInput {
    pub input: JsonObject,
    pub notes: Vec<String>,
    pub correction: Option<String>,
}

fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn dotted(path: &[ArgumentStep]) -> String {
    let parts: Vec<String> = path
        .iter()
        .map(|step| match step {
            ArgumentStep::Key(key) => key.clone(),
            ArgumentStep::Index(index) => index.to_string(),
        })
        .collect();
    if parts.is_empty() {
        "(root)".into()
    } else {
        parts.join(".")
    }
}

/// Items of one array are repaired from the last to the first, so that removing one does not move
/// those still to come. Other issues keep their places.
fn sort_for_repair(issues: &mut [ArgumentIssue]) {
    fn item(issue: &ArgumentIssue) -> Option<(&[ArgumentStep], usize)> {
        match issue.path.split_last() {
            Some((ArgumentStep::Index(index), parent)) => Some((parent, *index)),
            _ => None,
        }
    }
    for first in 0..issues.len() {
        for later in first + 1..issues.len() {
            if let (Some(a), Some(b)) = (item(&issues[first]), item(&issues[later]))
                && a.0 == b.0
                && b.1 > a.1
            {
                issues.swap(first, later);
            }
        }
    }
}

fn correction(
    tool: &str,
    issues: &[ArgumentIssue],
    notes: &[String],
    received: &[String],
) -> String {
    let mut lines = vec![format!(
        "Invalid arguments for tool \"{tool}\". Fix them and retry."
    )];
    for issue in issues.iter().take(12) {
        lines.push(format!("- {}: {}", dotted(&issue.path), issue.message));
    }
    let fields = if received.is_empty() {
        "(none)".into()
    } else {
        received.join(", ")
    };
    lines.push(format!("Received fields: {fields}"));
    if !notes.is_empty() {
        lines.push("Recognized corrections:".into());
        lines.extend(notes.iter().map(|entry| format!("- {entry}")));
    }
    lines.push("Send the complete call again in the schema above.".into());
    lines.join("\n")
}

/// Repairs `raw` against the advertised schema of `spec`. `check` is the validation the call must
/// pass, with everything the schema cannot say.
pub fn repair_tool_input(
    spec: &ToolSpec,
    raw: Value,
    check: &dyn Fn(&Value) -> Result<(), Vec<ArgumentIssue>>,
) -> RepairedInput {
    let tool = spec.name.as_str();
    let mut notes = Vec::new();
    let parsed = parse_tool_args(raw, !spec.mutating);
    let wrapped = parsed.as_array().is_some_and(|items| items.len() == 1);
    let mut input = unwrap_tool_object(parsed);
    if wrapped && input.is_object() {
        note(&mut notes, "Unwrapped a single argument object.".into());
    }
    if let (Value::String(text), Some(primary)) = (&input, primary_field(tool)) {
        note(
            &mut notes,
            format!("Wrapped a bare string as `{{ {primary}: \"...\" }}` for \"{tool}\"."),
        );
        input = Value::Object(JsonObject::from_iter([(
            primary.to_owned(),
            Value::String(text.clone()),
        )]));
    }
    let Some(object) = input.as_object() else {
        return RepairedInput {
            correction: Some(format!(
                "Invalid arguments for tool \"{tool}\": expected a JSON object, received {}.",
                kind_of(&input)
            )),
            input: JsonObject::new(),
            notes,
        };
    };
    let received: Vec<String> = object.keys().cloned().collect();
    let schema = Value::Object((*spec.parameters).clone());

    strip_optional_nulls(&mut input, &schema, &mut notes);
    apply_aliases(&mut input, &schema, tool, &mut notes);
    // MCP checks its own schema. Native tools may take more than their short schema advertises.
    if spec.source == ToolSource::Mcp {
        drop_unknown(&mut input, &schema, tool, &mut notes, None);
    }
    let mut failed = Vec::new();
    for pass in 0..4 {
        if pass < 3 {
            apply_path_links(&mut input, &schema, &mut notes);
        }
        let Err(mut issues) = check(&input) else {
            break;
        };
        if pass == 3 {
            failed = issues;
            break;
        }
        issues.truncate(20);
        sort_for_repair(&mut issues);
        for issue in &issues {
            if issue.unknown_keys.is_empty() {
                coerce::repair_path(&mut input, &issue.path, &schema, &mut notes);
            } else if let Some(node) = schema::schema_at(&schema, &issue.path)
                && let Some(value) = schema::navigate(&mut input, &issue.path)
            {
                drop_unknown(value, node, tool, &mut notes, Some(&issue.unknown_keys));
            }
        }
        strip_optional_nulls(&mut input, &schema, &mut notes);
        apply_aliases(&mut input, &schema, tool, &mut notes);
    }
    let correction = (!failed.is_empty()).then(|| correction(tool, &failed, &notes, &received));
    let input = match input {
        Value::Object(object) => object,
        _ => JsonObject::new(),
    };
    RepairedInput {
        input,
        notes,
        correction,
    }
}
