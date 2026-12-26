//! The `edit` tool: replaces exact text, or lines named by hash, in one file.

mod endings;
mod fuzzy;
mod hint;
mod matching;
mod plan;
mod run;

pub(crate) use run::link_target;

use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result};
use fl_events::ToolResult;
use fl_ports::{
    ArgumentIssue, ArgumentStep, InputSchema, PostWriteNotes, Tool, ToolContext, ToolSpec,
};
use fl_tool_util::HashEditOp;
use serde::Deserialize;
use serde_json::Value;

use crate::support::spec;

pub(crate) use endings::with_endings;
pub use hint::mismatch_hint;
pub use matching::{EditMatches, Match, MatchStrategy, find_edit_matches};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Replacement {
    old_string: String,
    new_string: String,
    #[serde(default)]
    replace_all: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditArgs {
    path: String,
    old_string: Option<String>,
    new_string: Option<String>,
    replace_all: Option<bool>,
    edits: Option<Vec<Replacement>>,
    hash_edits: Option<Vec<HashEditOp>>,
    why: Option<String>,
}

struct Edit {
    spec: ToolSpec,
    /// Also takes `hashEdits`, which only hashline models are told of.
    accepts: JsonObject,
    notes: Arc<dyn PostWriteNotes>,
}

fn issue(path: &[ArgumentStep], message: impl Into<String>) -> ArgumentIssue {
    ArgumentIssue {
        path: path.to_vec(),
        message: message.into(),
        unknown_keys: Vec::new(),
    }
}

fn key(name: &str) -> ArgumentStep {
    ArgumentStep::Key(name.into())
}

/// What the schema cannot say about which arguments go together.
fn check(args: &Value) -> Vec<ArgumentIssue> {
    let mut issues = Vec::new();
    let given = |name: &str| args.get(name).is_some();
    let items = args.get("hashEdits").and_then(Value::as_array);
    for (index, item) in items.into_iter().flatten().enumerate() {
        let op = item.get("op").and_then(Value::as_str).unwrap_or_default();
        let at = |name| [key("hashEdits"), ArgumentStep::Index(index), key(name)];
        if matches!(op, "replace" | "insert_after") && item.get("content").is_none() {
            issues.push(issue(
                &at("content"),
                format!("content is required for {op} hashEdits"),
            ));
        }
        if op == "insert_after" && item.get("end").is_some() {
            issues.push(issue(&at("end"), "insert_after cannot specify end"));
        }
    }
    let single = given("oldString") || given("newString");
    let modes = usize::from(single) + usize::from(given("edits")) + usize::from(given("hashEdits"));
    if modes > 1 {
        let name = if given("hashEdits") {
            "hashEdits"
        } else {
            "edits"
        };
        issues.push(issue(
            &[key(name)],
            "Pass either oldString/newString, edits, or hashEdits, not more than one",
        ));
    } else if modes == 0 || (single && !(given("oldString") && given("newString"))) {
        issues.push(issue(
            &[key("oldString")],
            "oldString and newString are required when edits or hashEdits is not provided",
        ));
    }
    issues
}

impl Tool for Edit {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Own(&self.accepts)
    }

    fn refine(&self, args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        let issues = check(&args);
        if issues.is_empty() {
            Ok(args)
        } else {
            Err(issues)
        }
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let notes = self.notes.clone();
        Box::pin(async move {
            let args = fl_base::json::read(args)?;
            run::run(args, context, notes).await
        })
    }
}

/// Replaces text in an existing file; `notes` adds what the change broke. Hashline models get it
/// under the specification of `edit.hashline.json`.
pub fn edit_tool(notes: Arc<dyn PostWriteNotes>) -> Arc<dyn Tool> {
    Arc::new(Edit {
        spec: spec(&fl_base::schema!("tools/edit.json")),
        accepts: (*spec(&fl_base::schema!("tools/edit.hashline.json")).parameters).clone(),
        notes,
    })
}
