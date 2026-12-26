//! What the schemas of the browser tools cannot say about their arguments.

use fl_base::utf16;
use fl_ports::{ArgumentIssue, ArgumentStep};
use serde_json::Value;

fn issue(path: Vec<ArgumentStep>, message: impl Into<String>) -> ArgumentIssue {
    ArgumentIssue {
        path,
        message: message.into(),
        unknown_keys: Vec::new(),
    }
}

fn unless(ok: bool, message: &str) -> Vec<ArgumentIssue> {
    if ok {
        Vec::new()
    } else {
        vec![issue(Vec::new(), message)]
    }
}

pub(super) fn go(args: &Value) -> Vec<ArgumentIssue> {
    unless(
        args.get("url").is_none() != args.get("to").is_none(),
        "Give url or to.",
    )
}

pub(super) fn tabs(args: &Value) -> Vec<ArgumentIssue> {
    let selects = args.get("operation").is_some_and(|name| name == "select");
    unless(!selects || args.get("id").is_some(), "select needs id.")
}

fn needs(step: &str) -> &'static [&'static str] {
    match step {
        "click" | "check" | "hover" => &["ref"],
        "fill" => &["ref", "text"],
        "type" => &["text"],
        "press" => &["key"],
        "select" => &["ref", "options"],
        "drag" => &["ref", "to"],
        "upload" => &["ref", "paths"],
        "point" => &["x", "y"],
        "handoff" => &["ask", "text"],
        _ => &[],
    }
}

/// The steps are flat, so that every provider reads the same schema; what each needs stands here.
pub(super) fn act(args: &Value) -> Vec<ArgumentIssue> {
    let steps = args.get("steps").and_then(Value::as_array);
    let mut issues = Vec::new();
    for (index, step) in steps.into_iter().flatten().enumerate() {
        let name = step.get("do").and_then(Value::as_str).unwrap_or_default();
        let text = step.get("text").and_then(Value::as_str).unwrap_or_default();
        let path = || {
            vec![
                ArgumentStep::Key("steps".into()),
                ArgumentStep::Index(index),
            ]
        };
        if name == "handoff" && utf16::len(text) > 300 {
            issues.push(issue(
                path(),
                "handoff takes a text of at most 300 characters.",
            ));
        }
        let missing = needs(name).iter().copied();
        let missing: Vec<&str> = missing.filter(|field| step.get(field).is_none()).collect();
        if !missing.is_empty() {
            issues.push(issue(
                path(),
                format!("{name} needs {}.", missing.join(" and ")),
            ));
        }
        let waits = ["text", "gone", "url"]
            .iter()
            .any(|field| step.get(field).is_some_and(|value| value != ""));
        if name == "wait" && !waits && step.get("ms").is_none() {
            issues.push(issue(path(), "wait needs text, gone, url or ms."));
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_step_without_what_it_needs_is_refused_where_it_stands() {
        let steps = json!({ "steps": [
            { "do": "click", "ref": "e1" }, { "do": "drag" }, { "do": "wait", "text": "" },
            { "do": "handoff", "ask": "code", "text": "x".repeat(301) },
        ]});
        let found: Vec<_> = act(&steps)
            .into_iter()
            .map(|issue| (issue.path[1].clone(), issue.message))
            .collect();
        let at = |index, text: &str| (ArgumentStep::Index(index), text.to_owned());
        assert_eq!(
            found,
            [
                at(1, "drag needs ref and to."),
                at(2, "wait needs text, gone, url or ms."),
                at(3, "handoff takes a text of at most 300 characters."),
            ]
        );
        assert!(go(&json!({ "to": "back" })).is_empty());
        assert_eq!(go(&json!({}))[0].message, "Give url or to.");
        assert_eq!(
            tabs(&json!({ "operation": "select" }))[0].message,
            "select needs id."
        );
    }
}
