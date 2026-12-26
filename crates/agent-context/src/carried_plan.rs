//! What a summary keeps of the plan the user approved.

use std::path::Path;

use fl_base::redact::redact;
use fl_base::strings::{fill, trim};
use fl_base::{paths, prompt, task, utf16};
use fl_events::Message;
use fl_events::todo::TodoStatus;
use serde_json::Value;

use crate::options::CompactionOptions;
use crate::sizes::text_tokens;

const MAX_PLAN_TOKENS: u64 = 8_000;
const MAX_PLAN_BYTES: u64 = 256 * 1024;
const MAX_ITEM_CHARS: usize = 240;

/// One step of a checklist update: its text and whether it is closed.
type Step = (String, bool);

/// The steps of a `todo` call in every form the tool takes; `None` when the tool refused it.
fn checklist(args: &Value) -> Option<Vec<Step>> {
    if args.get("op").and_then(Value::as_str) == Some("clear") {
        return Some(Vec::new());
    }
    let list = |key| args.get(key).and_then(Value::as_array);
    let steps = list("items").or_else(|| list("todos"))?;
    steps.iter().map(step).collect()
}

fn step(value: &Value) -> Option<Step> {
    let text = |key| value.get(key).and_then(Value::as_str);
    let content = trim(
        text("content")
            .or_else(|| text("step"))
            .or_else(|| text("text"))?,
    );
    if !(1..=MAX_ITEM_CHARS).contains(&utf16::len(content)) {
        return None;
    }
    let closed = [TodoStatus::Completed, TodoStatus::Cancelled].map(TodoStatus::as_str);
    let status = text("status").unwrap_or_default();
    Some((content.to_owned(), closed.contains(&status)))
}

/// Whether the checklist written since the approval has no open step. Steps an update leaves out
/// stay open, as the tool tells the model.
///
/// shortcut: a list that was compacted away counts as unfinished; store a mark if that hurts.
fn finished(messages: &[Message]) -> bool {
    let mut open: Vec<String> = Vec::new();
    let mut listed = false;
    for message in messages {
        match message {
            Message::Tool(result) if result.name == "plan_submit" => {
                open.clear();
                listed = false;
            }
            Message::Assistant(turn) => {
                let calls = turn.tool_calls.iter().filter(|call| call.name == "todo");
                for steps in calls.filter_map(|call| checklist(&call.args)) {
                    listed = !steps.is_empty();
                    open.retain(|known| listed && !steps.iter().any(|(text, _)| text == known));
                    open.extend(steps.into_iter().filter(|step| !step.1).map(|step| step.0));
                }
            }
            _ => {}
        }
    }
    listed && open.is_empty()
}

/// The approved plan for the end of a summary: its file, and its text when that is small enough for
/// the window. Empty without a plan or when it is done.
pub(crate) async fn carried_plan(
    options: &CompactionOptions,
    messages: &[Message],
    limit: u64,
) -> String {
    let context = &options.tool_context;
    let approved = options.approved_plan.as_ref();
    let plan = approved.and_then(|plan_of| plan_of(context.owner_session()));
    let Some(plan) = plan.filter(|_| !finished(messages)) else {
        return String::new();
    };
    let path = paths::resolve_from(&context.cwd, Path::new(&plan));
    let read = move || fl_base::fs::read_text(&path, MAX_PLAN_BYTES);
    let text = task::blocking("read plan", Box::new(read))
        .await
        .unwrap_or_default();
    let notice = format!(
        "\n\n{}",
        fill(&prompt!("plan-carried.md", trim), &[("path", &plan)])
    );
    if text.is_empty() || text_tokens(&text) > MAX_PLAN_TOKENS.min(limit / 5) {
        return notice;
    }
    format!("{notice}\n\n{}", trim(&redact(&text)))
}
