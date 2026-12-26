//! `todo`: the checklist of a run.

use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_events::todo::{TodoItem, TodoStatus};
use fl_ports::{ArgumentIssue, InputSchema, Tool, ToolContext, ToolSpec};
use serde_json::{Map, Value, json};

use crate::input::{check, fill_defaults, trim_key};
use crate::util;

pub fn todo_tool() -> Arc<dyn Tool> {
    Arc::new(Todo(util::spec(&fl_base::schema!("tools/todo.json"))))
}

struct Todo(ToolSpec);

/// `{ items }`, forgiving the fields of older shapes: `op`, `todos`, `step` and `text`.
fn normalized(raw: Value) -> Value {
    let Some(object) = raw.as_object() else {
        return raw;
    };
    if object.get("op").is_some_and(|op| op == "clear") {
        return json!({ "items": [] });
    }
    let source = ["items", "todos"]
        .iter()
        .find_map(|key| object.get(*key).and_then(Value::as_array));
    let Some(source) = source else {
        return raw;
    };
    let items: Vec<Value> = source
        .iter()
        .map(|entry| {
            let Some(entry) = entry.as_object() else {
                return entry.clone();
            };
            let mut item = Map::new();
            let content = ["content", "step"]
                .iter()
                .find_map(|key| entry.get(*key).filter(|value| value.is_string()))
                .or_else(|| entry.get("text"));
            if let Some(content) = content {
                item.insert("content".into(), content.clone());
            }
            let status = entry
                .get("status")
                .filter(|status| {
                    TodoStatus::ALL
                        .iter()
                        .any(|known| *status == known.as_str())
                })
                .cloned()
                .unwrap_or_else(|| "pending".into());
            item.insert("status".into(), status);
            Value::Object(item)
        })
        .collect();
    json!({ "items": items })
}

fn mark(status: TodoStatus) -> char {
    match status {
        TodoStatus::Completed => 'x',
        TodoStatus::InProgress => '~',
        TodoStatus::Pending => ' ',
        TodoStatus::Cancelled => '-',
    }
}

fn run(args: &Value, context: &ToolContext) -> ToolResult {
    let mut items: Vec<TodoItem> = args
        .get("items")
        .cloned()
        .and_then(|items| fl_base::json::from_value(items).ok())
        .unwrap_or_default();
    let contents: Vec<String> = items.iter().map(|item| item.content.clone()).collect();
    let kept = context
        .omitted_todos
        .as_ref()
        .map_or_else(Vec::new, |omitted| omitted(&contents));
    items.extend(kept.iter().map(|content| TodoItem {
        content: content.clone(),
        status: TodoStatus::Pending,
    }));
    // Only the first of the items in progress stays so.
    let mut active: Option<String> = None;
    let mut demoted = 0;
    for item in &mut items {
        item.content = fl_base::strings::trim(&item.content).to_owned();
        if item.status != TodoStatus::InProgress {
            continue;
        }
        if active.is_none() {
            active = Some(item.content.clone());
        } else {
            demoted += 1;
            item.status = TodoStatus::Pending;
        }
    }
    let count = |status| items.iter().filter(|item| item.status == status).count();
    let completed = count(TodoStatus::Completed);
    let in_progress = count(TodoStatus::InProgress);
    let pending = count(TodoStatus::Pending);
    let cancelled = count(TodoStatus::Cancelled);
    let total = items.len();
    let data = json!({
        "kind": "todo",
        "items": items,
        "stats": {
            "total": total,
            "completed": completed,
            "inProgress": in_progress,
            "pending": pending,
            "cancelled": cancelled,
        },
    });
    if items.is_empty() {
        return ToolResult {
            data: Some(data),
            ..ToolResult::ok("Checklist cleared.".into())
        };
    }
    let mut parts = vec![format!("{completed}/{total} completed")];
    for (count, label) in [
        (in_progress, "in progress"),
        (pending, "pending"),
        (cancelled, "cancelled"),
    ] {
        if count > 0 {
            parts.push(format!("{count} {label}"));
        }
    }
    let now = active.map_or_else(String::new, |content| format!(" Active: {content}"));
    let mut lines = vec![format!("Checklist updated ({}).{now}", parts.join(", "))];
    lines.extend(
        items.iter().enumerate().map(|(index, item)| {
            format!("{}. [{}] {}", index + 1, mark(item.status), item.content)
        }),
    );
    let mut notices = Vec::new();
    if demoted > 0 {
        notices.push(format!(
            "Only one task can be in_progress at a time; demoted {demoted} extra item(s) to pending."
        ));
    }
    if !kept.is_empty() {
        notices.push(format!(
            "Kept {} unfinished item(s) missing from this update. To close an item, send it as completed or cancelled.",
            kept.len()
        ));
    }
    ToolResult {
        notice: (!notices.is_empty()).then(|| notices.join("\n")),
        data: Some(data),
        ..ToolResult::ok(lines.join("\n"))
    }
}

impl Tool for Todo {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Unchecked
    }

    fn refine(&self, args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        let mut args = normalized(args);
        let items = args.get_mut("items").and_then(Value::as_array_mut);
        for item in items.into_iter().flatten() {
            trim_key(item, "content");
        }
        let issues = check(&self.0.parameters, &args);
        if !issues.is_empty() {
            return Err(issues);
        }
        fill_defaults(&Value::Object((*self.0.parameters).clone()), &mut args);
        Ok(args)
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        util::done(run(&args, &context))
    }
}
