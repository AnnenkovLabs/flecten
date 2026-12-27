//! The five fields of a page summary and the model's answer that fills them.

use fl_base::strings::trim;
use fl_events::context_summary::SummaryFields;
use serde_json::{Map, Value};

/// A field of a summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageField {
    Changed,
    Where,
    Rules,
    Next,
    Risks,
}

impl PageField {
    /// The fields in the order of a page.
    pub const ALL: [PageField; 5] = [
        Self::Changed,
        Self::Where,
        Self::Rules,
        Self::Next,
        Self::Risks,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Changed => "Changed",
            Self::Where => "Where",
            Self::Rules => "Rules to keep",
            Self::Next => "Next step",
            Self::Risks => "Open risks",
        }
    }

    pub fn of(self, fields: &SummaryFields) -> &str {
        match self {
            Self::Changed => &fields.changed,
            Self::Where => &fields.r#where,
            Self::Rules => &fields.rules,
            Self::Next => &fields.next,
            Self::Risks => &fields.risks,
        }
    }

    pub(crate) fn of_mut(self, fields: &mut SummaryFields) -> &mut String {
        match self {
            Self::Changed => &mut fields.changed,
            Self::Where => &mut fields.r#where,
            Self::Rules => &mut fields.rules,
            Self::Next => &mut fields.next,
            Self::Risks => &mut fields.risks,
        }
    }
}

/// The text inside a Markdown fence around JSON, or the text itself.
pub fn strip_json_fence(text: &str) -> &str {
    let trimmed = trim(text);
    let start = if trimmed.starts_with("```") {
        Some(0)
    } else {
        trimmed.find("\n```").map(|at| at + 1)
    };
    let body = start.and_then(|start| trimmed[start..].split_once('\n'));
    let Some((_, body)) = body else {
        return trimmed;
    };
    trim(body.rfind("```").map_or(body, |end| &body[..end]))
}

/// The keys of the answer, as the schema names them.
const KEYS: [&str; 5] = [
    "progress",
    "locations",
    "instructions",
    "nextSteps",
    "risks",
];

/// Checks an answer; the error names what is wrong without repeating any of it.
pub(crate) fn summary_fields(mut answer: Map<String, Value>) -> Result<SummaryFields, String> {
    let mut problems = Vec::new();
    let texts = KEYS.map(|key| match answer.remove(key).map(joined) {
        Some(Value::String(text)) if !trim(&text).is_empty() => trim(&text).to_owned(),
        Some(Value::String(_)) => {
            problems.push(format!("{key}:too_small"));
            String::new()
        }
        _ => {
            problems.push(format!("{key}:invalid_type"));
            String::new()
        }
    });
    if !answer.is_empty() {
        problems.push("response:unrecognized_keys".to_owned());
    }
    if !problems.is_empty() {
        return Err(problems.join(", "));
    }
    let [changed, r#where, rules, next, risks] = texts;
    Ok(SummaryFields {
        changed,
        r#where,
        rules,
        next,
        risks,
    })
}

/// A list of strings, as models often answer for risks, reads as one text.
fn joined(value: Value) -> Value {
    let Value::Array(items) = &value else {
        return value;
    };
    let lines: Option<Vec<&str>> = items.iter().map(Value::as_str).collect();
    match lines {
        Some(lines) => Value::String(lines.join("\n")),
        None => value,
    }
}

pub(crate) fn answer_object(text: &str) -> Result<Map<String, Value>, String> {
    match fl_base::json::parse(strip_json_fence(text)) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err("response:invalid_type".to_owned()),
        Err(_) => Err("summary_json_invalid".to_owned()),
    }
}

/// A standard JSON answer, checked before it can replace the history of the model.
pub fn parse_page_summary(text: &str) -> Option<SummaryFields> {
    summary_fields(answer_object(text).ok()?).ok()
}
