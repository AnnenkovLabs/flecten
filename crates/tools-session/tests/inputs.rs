//! What becomes of the arguments of a call, as models write them.

use std::sync::Arc;

use fl_events::{ToolCall, ToolResult};
use fl_ports::testing::{FakeTool, tool_limits};
use fl_ports::{PreparedCall, Tool, ToolLoading, ToolRegistry};
use fl_tools_fs::{glob_tool, read_tool};
use fl_tools_session::{
    Registry, RegistryOptions, ask_tool, context_tool, done_tool, lsp_tool, todo_tool,
};
use fl_tools_shell::{bash_tool, jobs_tool, terminal_tool};
use fl_tools_web::web_fetch_tool;
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    let mut waiting = FakeTool::new("demo", "");
    waiting.spec.loading = Some(ToolLoading::Rare);
    let tools: Vec<Arc<dyn Tool>> = vec![
        ask_tool(),
        todo_tool(),
        done_tool(true),
        context_tool(),
        lsp_tool(),
        read_tool(false),
        glob_tool(),
        bash_tool(),
        terminal_tool(),
        jobs_tool(),
        web_fetch_tool().expect("a client"),
        Arc::new(waiting),
    ];
    let mut options = RegistryOptions::new(tool_limits());
    options.deferred = true;
    Registry::new(tools, options)
}

fn prepare(name: &str, args: &Value) -> Result<PreparedCall, Box<ToolResult>> {
    registry().prepare(&ToolCall {
        id: "1".into(),
        name: name.into(),
        args: args.clone(),
        extra_content: None,
    })
}

#[test]
fn a_call_is_understood_in_the_words_of_other_programs() {
    let one = |options: Value, more: Value| {
        let mut question = json!({ "header": "Which?", "question": "Which?", "options": options });
        for (key, value) in more.as_object().expect("fields") {
            question[key] = value.clone();
        }
        json!({ "questions": [question] })
    };
    let candidate = json!({
        "key": "context/host", "topics": ["servers"], "appliesWhen": "deploying",
        "expiresAt": "2030-01-01T00:00:00Z",
    });
    let done =
        json!({ "summary": "Ready", "evidence": ["passed"], "memoryCandidates": [candidate] });
    let wrapped = json!([{ "file_path": "x.ts", "limit": "5", "offset": null }]);
    let remote = json!({ "op": "submit", "remote": { "host": "fixture", "cwd": "/project" }, "argv": ["fixture"] });
    let target = json!({ "host": "fixture", "port": 22, "cwd": "/project", "python": "python3" });
    let completed = json!({ "op": "submit", "remote": target, "argv": ["fixture"] });
    let labels = json!([{ "label": "A" }, { "label": "B" }]);
    let mut background = one(labels.clone(), json!({}));
    background["background"] = true.into();
    for (name, args, tool, expected) in [
        (
            "ask",
            json!({ "question": "Which?", "options": ["A", "B"], "isMultiSelect": true, "isOther": false }),
            "ask",
            one(
                labels.clone(),
                json!({ "multiple": true, "allowCustom": false }),
            ),
        ),
        (
            "ask",
            json!({ "questions": [{ "question": "Which?", "options": "[\"A\",\"B\"]", "multiple": "true" }] }),
            "ask",
            one(labels, json!({ "multiple": true })),
        ),
        (
            "request_user_input_async",
            json!({ "async": true, "questions": [{ "question": "Which?", "options": ["A", "B"] }] }),
            "ask",
            background,
        ),
        (
            "update_plan",
            json!({ "plan": [{ "step": "Inspect", "status": "completed" }] }),
            "todo",
            json!({ "items": [{ "content": "Inspect", "status": "completed" }] }),
        ),
        (
            "todo",
            json!({ "op": "clear" }),
            "todo",
            json!({ "items": [] }),
        ),
        (
            "todo",
            json!({ "op": "set", "todos": [
                { "id": "1", "text": "A", "status": "in_progress" },
                { "id": "2", "content": "B", "status": null, "priority": "high" },
            ] }),
            "todo",
            json!({ "items": [
                { "content": "A", "status": "in_progress" }, { "content": "B", "status": "pending" },
            ] }),
        ),
        (
            "terminal",
            json!({ "op": "resize", "cols": 90 }),
            "terminal",
            json!({ "op": "resize", "cols": 90 }),
        ),
        ("done", done.clone(), "done", done),
        (
            "read_file",
            wrapped.clone(),
            "read",
            json!({ "path": "x.ts", "limit": 5 }),
        ),
        (
            "read_file",
            Value::String(wrapped.to_string()),
            "read",
            json!({ "path": "x.ts", "limit": 5 }),
        ),
        (
            "compact",
            json!({ "focus": "next" }),
            "context",
            json!({ "op": "compact", "focus": "next" }),
        ),
        (
            "context",
            json!({ "operation": "begin", "title": "Inspect", "objective": "Check files" }),
            "context",
            json!({ "op": "begin", "title": "Inspect", "objective": "Check files" }),
        ),
        (
            "context",
            json!({ "op": "complete", "summary": "ok", "next": "done", "evidence": "passed" }),
            "context",
            json!({ "op": "complete", "summary": "ok", "next": "done", "evidence": ["passed"] }),
        ),
        (
            "tool_search",
            json!({ "names": "demo" }),
            "tool_search",
            json!({ "names": ["demo"] }),
        ),
        (
            "glob",
            json!({ "pattern": null }),
            "glob",
            json!({ "pattern": "*" }),
        ),
        ("bash", remote, "bash", completed),
    ] {
        let prepared = prepare(name, &args)
            .unwrap_or_else(|refused| panic!("{name} {args}: {:?}", refused.error));
        assert_eq!(
            (prepared.call.name.as_str(), prepared.call.args),
            (tool, expected),
            "{args}"
        );
    }
    let hover = json!({ "op": "hover", "symbol": "main", "path": "x.ts" });
    assert!(prepare("lsp", &hover).is_ok());
}

#[test]
fn a_call_that_cannot_work_is_refused_with_the_field() {
    let remote = json!({ "host": "fixture", "cwd": "/project" });
    let wrapped = json!({ "path": "x.ts" });
    for (name, args, field) in [
        (
            "context",
            json!({ "op": "begin", "title": "Inspect" }),
            "objective",
        ),
        ("context", json!({ "op": "read" }), "page"),
        (
            "context",
            json!({ "op": "complete", "summary": "Ready" }),
            "evidence",
        ),
        (
            "context",
            json!({ "op": "search", "query": "test", "limit": 201 }),
            "limit",
        ),
        ("tool_search", json!({}), "names"),
        ("lsp", json!({ "op": "hover", "path": "x.ts" }), "line"),
        (
            "bash",
            json!({ "command": "test", "interactive": true, "expectedOutputs": [{ "path": "out.txt" }] }),
            "expectedOutputs",
        ),
        ("web_fetch", json!({ "url": "file:///example" }), "url"),
        // A remote job never becomes a local command.
        (
            "bash",
            json!({ "command": "fixture", "remote": remote, "argv": ["fixture"] }),
            "remote",
        ),
        (
            "bash",
            json!({ "op": "submit", "remote": remote, "argv": [] }),
            "argv",
        ),
        (
            "jobs",
            json!({ "op": "wait", "id": "job-1", "timeoutMs": 0 }),
            "timeoutMs",
        ),
        (
            "jobs",
            json!({ "op": "wait", "id": "job-1", "timeoutMs": 2_000_000 }),
            "timeoutMs",
        ),
        ("read", json!([]), "read"),
        ("read", json!(["hello"]), "read"),
        ("read", json!([wrapped, wrapped]), "read"),
        ("ask", json!({}), "questions"),
    ] {
        let refused = prepare(name, &args)
            .err()
            .unwrap_or_else(|| panic!("{name} {args}"));
        let error = refused.error.unwrap_or_default();
        assert!(error.contains(field), "{name} {args}: {error}");
        assert_eq!(
            refused.data.expect("data")["errorKind"],
            "invalid_args",
            "{args}"
        );
    }
}
