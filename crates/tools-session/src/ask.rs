//! `ask`: questions to the person, waited for or posted in the background.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use fl_base::strings::trim;
use fl_base::{BoxFuture, Result, utf16};
use fl_events::ToolResult;
use fl_ports::{ArgumentIssue, InputSchema, Tool, ToolContext, ToolSpec};
use fl_proto::question::{
    QuestionItem, QuestionOption, QuestionPrompt, QuestionStatus, format_question_answers,
};
use serde_json::{Map, Value, json};

use crate::input::{check, fill_defaults, trim_key};
use crate::util::{self, fail};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const STOPPED: &str = "Question cancelled because the run stopped.";

pub fn ask_tool() -> Arc<dyn Tool> {
    Arc::new(Ask(util::spec(&fl_base::schema!("tools/ask.json"))))
}

struct Ask(ToolSpec);

fn option(value: &Value) -> Value {
    match value.as_str().map(trim) {
        Some(label) if !label.is_empty() => json!({ "label": label }),
        _ => value.clone(),
    }
}

fn fallback_header(question: Option<&str>, index: usize) -> String {
    let first = question
        .map(|question| trim(question).split('\n').next().unwrap_or_default())
        .unwrap_or_default();
    if first.is_empty() {
        format!("Question {}", index + 1)
    } else if utf16::len(first) > 30 {
        format!("{}...", utf16::head(first, 27).trim_end())
    } else {
        first.to_owned()
    }
}

/// The first of the keys that has a value: old calls used other names.
fn either<'a>(entry: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .filter_map(|key| entry.get(*key))
        .find(|value| !value.is_null())
}

fn question(entry: &Value, index: usize) -> Value {
    let Some(entry) = entry.as_object() else {
        return entry.clone();
    };
    let text = |key: &str| {
        entry
            .get(key)
            .and_then(Value::as_str)
            .map(trim)
            .filter(|text| !text.is_empty())
    };
    let header = match text("header") {
        Some(header) => utf16::head(header, 40).to_owned(),
        None => fallback_header(entry.get("question").and_then(Value::as_str), index),
    };
    let mut out = Map::new();
    if let Some(id) = text("id") {
        out.insert("id".into(), id.into());
    }
    out.insert("header".into(), header.into());
    if let Some(asked) = entry.get("question") {
        out.insert("question".into(), asked.clone());
    }
    match entry.get("options") {
        Some(Value::Array(options)) => {
            out.insert("options".into(), options.iter().map(option).collect());
        }
        Some(other) => {
            out.insert("options".into(), other.clone());
        }
        None => {}
    }
    if let Some(multiple) = either(entry, &["multiple", "isMultiSelect"]) {
        out.insert("multiple".into(), multiple.clone());
    }
    if let Some(custom) = either(entry, &["allowCustom", "isOther"]) {
        out.insert("allowCustom".into(), custom.clone());
    }
    Value::Object(out)
}

/// `{ questions }`, or the single question of an old call.
fn normalized(raw: Value) -> Value {
    let Some(object) = raw.as_object() else {
        return raw;
    };
    let questions = match object.get("questions") {
        Some(Value::Array(questions)) => questions
            .iter()
            .enumerate()
            .map(|(index, entry)| question(entry, index))
            .collect(),
        _ if object.get("question").is_some_and(Value::is_string) => vec![question(&raw, 0)],
        _ => return raw,
    };
    let mut out = json!({ "questions": questions });
    if let Some(background) = either(object, &["background", "nonBlocking", "async"]) {
        out["background"] = background.clone();
    }
    out
}

fn trim_all(args: &mut Value) {
    let Some(questions) = args.get_mut("questions").and_then(Value::as_array_mut) else {
        return;
    };
    for question in questions {
        for key in ["id", "header", "question"] {
            trim_key(question, key);
        }
        let options = question.get_mut("options").and_then(Value::as_array_mut);
        for option in options.into_iter().flatten() {
            trim_key(option, "label");
            trim_key(option, "description");
        }
    }
}

fn items(args: &Value) -> Vec<QuestionItem> {
    let mut used = HashSet::new();
    let questions = args.get("questions").and_then(Value::as_array);
    questions
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(index, entry)| {
            let text = |key| util::text(entry, key).unwrap_or_default().to_owned();
            let mut id =
                util::text(entry, "id").map_or_else(|| format!("q{}", index + 1), str::to_owned);
            while used.contains(&id) {
                id = format!("{id}_{}", index + 1);
            }
            used.insert(id.clone());
            let options = entry.get("options").and_then(Value::as_array);
            QuestionItem {
                id,
                header: text("header"),
                question: text("question"),
                options: options
                    .into_iter()
                    .flatten()
                    .map(|option| QuestionOption {
                        label: util::text(option, "label").unwrap_or_default().to_owned(),
                        description: util::text(option, "description")
                            .filter(|text| !text.is_empty())
                            .map(str::to_owned),
                    })
                    .collect(),
                multiple: util::flag(entry, "multiple").filter(|multiple| *multiple),
                allow_custom: util::flag(entry, "allowCustom").filter(|allow| !*allow),
                kind: None,
                plan: None,
            }
        })
        .collect()
}

fn outcome(ok: bool, output: String, error: Option<String>, data: Value) -> ToolResult {
    ToolResult {
        ok,
        output,
        error,
        data: Some(data),
        ..ToolResult::default()
    }
}

async fn run(args: Value, context: ToolContext) -> ToolResult {
    if context.signal.is_aborted() {
        let data =
            json!({ "kind": "question", "status": "aborted", "questions": [], "answers": [] });
        return outcome(false, String::new(), Some(STOPPED.into()), data);
    }
    let questions = items(&args);
    let shown = json!(questions);
    let Some(gate) = &context.questions else {
        let data = json!({ "kind": "question", "status": "unavailable", "questions": shown, "answers": [] });
        let error = "Interactive user questions are unavailable in this execution scope. Choose a sensible default or explain what decision is needed in your response.";
        return outcome(false, String::new(), Some(error.into()), data);
    };
    let id = fl_base::hash::new_id("q");
    let background = util::flag(&args, "background") == Some(true);
    let prompt = QuestionPrompt {
        id: id.clone(),
        call_id: context.call_id.as_deref().map(str::to_owned),
        actor: context.permission_actor.as_deref().map(str::to_owned),
        background: background.then_some(true),
        questions: questions.clone(),
    };
    if background && gate.ask_background(prompt.clone()).is_some() {
        let data = json!({ "kind": "question", "id": id, "status": "pending", "background": true, "questions": shown, "answers": [] });
        let output = "Question posted in the background. Continue independent work; the user's answer will arrive asynchronously when they reply.";
        return outcome(true, output.into(), None, data);
    }
    let resolution = match gate.ask(prompt, context.signal.clone()).await {
        Ok(resolution) => resolution,
        Err(error) => return fail(error.message),
    };
    let mut data = json!({ "kind": "question", "id": id, "status": resolution.status.as_str(), "questions": shown, "answers": [] });
    match resolution.status {
        QuestionStatus::Aborted => outcome(false, String::new(), Some(STOPPED.into()), data),
        QuestionStatus::Dismissed => {
            let note = resolution
                .note
                .as_deref()
                .map(trim)
                .filter(|note| !note.is_empty());
            let error = match note {
                Some(note) => {
                    data["note"] = note.into();
                    format!("User dismissed the question with note: {note}")
                }
                None => "User dismissed the question without answering. Do not assume an answer; pause or explain what is needed.".into(),
            };
            outcome(false, String::new(), Some(error), data)
        }
        QuestionStatus::Answered => {
            let note = resolution.note.as_deref().filter(|note| !note.is_empty());
            data["answers"] = json!(resolution.answers);
            if let Some(note) = note {
                data["note"] = note.into();
            }
            let output =
                format_question_answers(&questions, &resolution.answers, note, "User answered:");
            outcome(true, output, None, data)
        }
    }
}

impl Tool for Ask {
    fn spec(&self) -> &ToolSpec {
        &self.0
    }

    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Unchecked
    }

    fn refine(&self, args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        let mut args = normalized(args);
        trim_all(&mut args);
        let issues = check(&self.0.parameters, &args);
        if !issues.is_empty() {
            return Err(issues);
        }
        fill_defaults(&Value::Object((*self.0.parameters).clone()), &mut args);
        Ok(args)
    }

    fn timeout(&self, _args: &Value, _context: &ToolContext) -> Option<Duration> {
        Some(DAY)
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move { Ok(run(args, context).await) })
    }
}
