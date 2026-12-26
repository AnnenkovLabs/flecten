use std::sync::Arc;

use fl_events::{ToolCall, ToolResult};
use fl_ports::testing::{tool_context, tool_limits};
use fl_ports::{Tool, ToolContext, ToolRegistry};
use fl_tools_session::{
    Registry, RegistryOptions, ask_tool, context_tool, done_tool, lsp_tool, memory_read_tool,
    memory_tool, task_tool, todo_tool,
};
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    let tools: Vec<Arc<dyn Tool>> = vec![
        ask_tool(),
        todo_tool(),
        done_tool(true),
        context_tool(),
        memory_tool(),
        lsp_tool(),
        task_tool(),
    ];
    Registry::new(tools, RegistryOptions::new(tool_limits()))
}

fn call(name: &str, args: Value) -> ToolCall {
    ToolCall {
        id: "1".into(),
        name: name.into(),
        args,
        extra_content: None,
    }
}

async fn run(name: &str, args: Value, context: ToolContext) -> ToolResult {
    let registry = registry();
    match registry.prepare(&call(name, args)) {
        Ok(prepared) => registry.run(prepared, context).await,
        Err(refused) => *refused,
    }
}

#[tokio::test]
async fn todo_keeps_one_active_item_and_what_was_left_out() {
    let dir = fl_base::testing::temp_dir();
    let mut context = tool_context(dir.as_ref());
    context.omitted_todos = Some(Arc::new(|_| vec!["write docs".into()]));
    let args = json!({ "todos": [
        { "step": " read ", "status": "in_progress" },
        { "content": "fix", "status": "in_progress" },
    ] });
    let result = run("todo", args, context).await;
    assert_eq!(
        result.output,
        "Checklist updated (0/3 completed, 1 in progress, 2 pending). Active: read\n1. [~] read\n2. [ ] fix\n3. [ ] write docs"
    );
    let notice = result.notice.expect("notice");
    assert!(notice.contains("demoted 1") && notice.contains("Kept 1"));
    let cleared = run("todo", json!({ "todos": [] }), tool_context(dir.as_ref())).await;
    assert_eq!(cleared.output, "Checklist cleared.");
    assert_eq!(cleared.data.expect("data")["items"], json!([]));
}

#[test]
fn old_shapes_of_ask_are_accepted() {
    let registry = registry();
    let args = json!({ "question": "Which one?", "options": ["a", "b"], "nonBlocking": true });
    let prepared = registry.prepare(&call("ask", args)).expect("prepared");
    assert_eq!(
        prepared.call.args,
        json!({
            "questions": [{ "header": "Which one?", "question": "Which one?", "options": [{ "label": "a" }, { "label": "b" }] }],
            "background": true,
        })
    );
}

#[tokio::test]
async fn done_survives_missing_memory() {
    let dir = fl_base::testing::temp_dir();
    let args = json!({ "summary": "s", "evidence": ["e"], "memoryCandidates": [{ "bad": 1 }] });
    let result = run("done", args, tool_context(dir.as_ref())).await;
    assert!(result.ok);
    assert_eq!(result.terminate, Some(true));
    assert!(result.output.contains("Memory capture failed"));
}

#[test]
fn operations_need_their_fields() {
    let registry = registry();
    let refused = |name: &str, args: Value| {
        registry
            .prepare(&call(name, args))
            .err()
            .and_then(|result| result.error)
    };
    assert!(
        refused("task", json!({ "operation": "send", "id": "a" }))
            .is_some_and(|e| e.contains("message"))
    );
    assert!(
        refused("lsp", json!({ "op": "hover", "path": "a.rs" }))
            .is_some_and(|e| e.contains("line"))
    );
    assert!(refused("memory", json!({ "operation": "read" })).is_some());
    assert_eq!(
        refused("context", json!({ "summary": null, "focus": "x" })),
        None
    );
    assert!(
        memory_read_tool()
            .refine(json!({ "operation": "forget", "id": "a", "expectedRevision": 1 }))
            .is_err()
    );
}

#[test]
fn slips_in_memory_and_context_calls_are_repaired() {
    let registry = registry();
    let args = |name: &str, args: Value| {
        let prepared = registry.prepare(&call(name, args));
        prepared
            .map_err(|refused| refused.error)
            .expect(name)
            .call
            .args
    };
    assert_eq!(
        args("context", json!({ "op": "read", "page": "3", "extra": 1 })),
        json!({ "op": "read", "page": 3 })
    );
    assert_eq!(
        args("context", json!({ "page": 3.0, "op": "read" })).to_string(),
        r#"{"page":3,"op":"read"}"#
    );
    assert_eq!(
        args(
            "memory",
            json!({ "operation": "read", "ids": "[\"a\"]", "extra": 1 })
        ),
        json!({ "operation": "read", "ids": ["a"] })
    );
    let save = json!({
        "operation": "save", "key": "k/a", "summary": "s", "content": "c", "reason": "r",
        "evidence": [{ "role": "user", "quote": "Keep it so." }],
    });
    let saved = args("memory", save).to_string();
    let filled = r#""operation":"save","kind":"context","priority":"normal"}"#;
    assert!(saved.ends_with(filled), "{saved}");
    let refused = registry
        .prepare(&call("memory", json!({ "id": "a" })))
        .err()
        .and_then(|result| result.error)
        .expect("no operation");
    assert!(
        refused.contains("- operation: Required field is missing"),
        "{refused}"
    );
}

#[test]
fn a_language_server_answer_names_its_file() {
    let from = lsp_tool().provenance(&json!({ "op": "symbols", "path": "a.ts" }));
    assert_eq!(json!(from), json!({ "source": "file", "ref": "a.ts" }));
}
