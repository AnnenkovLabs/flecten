//! `done`: the model ends its task, and may offer what to remember.

use std::sync::Arc;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Result, utf16};
use fl_events::ToolResult;
use fl_events::memory_command::{MemoryReference, check_memory_references};
use fl_ports::{InputSchema, Tool, ToolContext, ToolSpec};
use serde_json::{Value, json};

use crate::util::{self, fail};

/// `with_memory` is false for a run without project memory, which does not offer candidates.
pub fn done_tool(with_memory: bool) -> Arc<dyn Tool> {
    let spec = if with_memory {
        util::spec(&fl_base::schema!("tools/done.json"))
    } else {
        util::spec(&fl_base::schema!("tools/done.no-memory.json"))
    };
    // Completion is authoritative; memory candidates are checked where they are captured.
    let mut accepted = (*spec.parameters).clone();
    if let Some(Value::Object(properties)) = accepted.get_mut("properties") {
        properties.insert("memoryCandidates".into(), json!({}));
    }
    Arc::new(Done { spec, accepted })
}

struct Done {
    spec: ToolSpec,
    accepted: JsonObject,
}

async fn capture(candidates: Value, context: &ToolContext) -> ToolResult {
    match &context.memory {
        Some(memory) => memory.finish(candidates).await,
        None => fail("Project memory is unavailable in this execution scope"),
    }
}

fn references(memory: &ToolResult) -> Option<Value> {
    if !memory.ok || memory.output.is_empty() {
        return None;
    }
    let found = memory.data.as_ref()?.get("memoryReferences")?;
    let parsed: Vec<MemoryReference> = fl_base::json::from_value(found.clone()).ok()?;
    check_memory_references(&parsed, "").ok()?;
    Some(found.clone())
}

async fn run(args: Value, context: ToolContext) -> ToolResult {
    let summary = util::text(&args, "summary").unwrap_or_default().to_owned();
    let evidence: Vec<&str> = args
        .get("evidence")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut lines = vec![
        "Task marked done.".to_owned(),
        format!("Summary: {summary}"),
        "Evidence:".to_owned(),
    ];
    lines.extend(evidence.iter().map(|item| format!("- {item}")));
    let memory = match args.get("memoryCandidates") {
        Some(candidates) => Some(capture(candidates.clone(), &context).await),
        None => None,
    };
    if let Some(memory) = &memory {
        lines.push(if memory.ok {
            memory.output.clone()
        } else {
            let error = memory.error.as_deref().unwrap_or("Unknown memory failure");
            format!(
                "Memory capture failed: {}. Task completion was preserved.",
                utf16::head(error, 500)
            )
        });
    }
    let mut data = json!({ "kind": "done", "summary": summary, "evidence": evidence });
    if let Some(references) = memory.as_ref().and_then(references) {
        data["memoryReferences"] = references;
    }
    ToolResult {
        data: Some(data),
        terminate: Some(true),
        ..ToolResult::ok(lines.join("\n"))
    }
}

impl Tool for Done {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn input_schema(&self) -> InputSchema<'_> {
        InputSchema::Own(&self.accepted)
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        Box::pin(async move { Ok(run(args, context).await) })
    }
}
