//! What the tools take and tell about themselves.

use std::sync::Arc;
use std::time::Duration;

use fl_ports::testing::tool_context;
use fl_ports::{ArgumentStep, Tool};
use fl_tools_shell::{bash_tool, batch_exec_tool, jobs_tool, terminal_tool};
use serde_json::{Value, json};

fn problem(tool: &Arc<dyn Tool>, args: Value) -> Option<(String, String)> {
    let issues = tool.refine(args).err()?;
    let key = match issues[0].path.first() {
        Some(ArgumentStep::Key(key)) => key.clone(),
        _ => String::new(),
    };
    Some((key, issues[0].message.clone()))
}

#[test]
fn incomplete_calls_are_refused_with_the_reason() {
    let (bash, jobs, terminal) = (bash_tool(), jobs_tool(), terminal_tool());
    let target = json!({ "host": "box", "cwd": "/work" });
    for (tool, args, key, message) in [
        (
            &bash,
            json!({}),
            "command",
            "command is required for op='run'",
        ),
        (
            &bash,
            json!({ "command": " " }),
            "command",
            "command is required for op='run'",
        ),
        (
            &bash,
            json!({ "command": "ls", "background": true, "interactive": true }),
            "interactive",
            "Choose either background=true or interactive=true, not both.",
        ),
        (
            &bash,
            json!({ "command": "ls", "background": true, "expectedOutputs": [{ "path": "a" }] }),
            "expectedOutputs",
            "Output verification requires a non-interactive foreground command.",
        ),
        (
            &bash,
            json!({ "command": "ls", "timeoutMs": 600_001 }),
            "timeoutMs",
            "run timeoutMs cannot exceed 600000.",
        ),
        (
            &bash,
            json!({ "op": "write", "id": "a" }),
            "input",
            "write needs input",
        ),
        (&bash, json!({ "op": "wait" }), "id", "wait needs id"),
        (&jobs, json!({ "op": "stop" }), "id", "stop needs id"),
        (
            &jobs,
            json!({ "op": "submit" }),
            "",
            "Remote submit requires remote and argv",
        ),
        (
            &jobs,
            json!({ "op": "status", "id": "job-1", "remote": target }),
            "",
            "remote and argv are only valid for submit; other operations use the saved id",
        ),
        (
            &terminal,
            json!({ "op": "run" }),
            "command",
            "run needs command",
        ),
        (
            &terminal,
            json!({ "op": "write" }),
            "input",
            "write needs input",
        ),
        (
            &terminal,
            json!({ "op": "resize" }),
            "cols",
            "resize needs cols or rows",
        ),
    ] {
        let expected = Some((key.to_owned(), message.to_owned()));
        assert_eq!(problem(tool, args.clone()), expected, "{args}");
    }
    let submit = json!({ "op": "submit", "remote": target, "argv": ["make"] });
    for (tool, args) in [
        (&bash, json!({ "command": "ls" })),
        (
            &bash,
            json!({ "op": "wait", "id": "job-1", "timeoutMs": 900_000 }),
        ),
        (&bash, submit.clone()),
        (&jobs, submit),
        (&jobs, json!({ "op": "list" })),
        (&terminal, json!({ "op": "resize", "rows": 40 })),
    ] {
        assert_eq!(problem(tool, args.clone()), None, "{args}");
    }
}

#[test]
fn a_call_gets_more_time_than_the_work_it_waits_for() {
    let folder = fl_base::testing::temp_dir();
    let context = tool_context(&folder);
    let seconds = |tool: &Arc<dyn Tool>, args: Value| {
        tool.timeout(&args, &context)
            .as_ref()
            .map(Duration::as_secs)
    };
    let batch = batch_exec_tool(Vec::new());
    assert_eq!(seconds(&bash_tool(), json!({ "command": "ls" })), Some(610));
    assert_eq!(
        seconds(&bash_tool(), json!({ "command": "ls", "timeoutMs": 5000 })),
        Some(15)
    );
    assert_eq!(
        seconds(&bash_tool(), json!({ "op": "wait", "id": "job-1" })),
        Some(1810)
    );
    assert_eq!(
        seconds(&jobs_tool(), json!({ "op": "wait", "timeoutMs": 60_000 })),
        Some(70)
    );
    assert_eq!(
        seconds(&terminal_tool(), json!({ "op": "run", "command": "ls" })),
        Some(610)
    );
    assert_eq!(seconds(&terminal_tool(), json!({ "op": "read" })), Some(30));
    assert_eq!(seconds(&batch, json!({ "code": "" })), Some(40));
    assert_eq!(
        seconds(&batch, json!({ "code": "", "timeoutMs": 1000 })),
        Some(11)
    );
}

#[test]
fn the_source_of_an_answer_is_named() {
    let named = |tool: Arc<dyn Tool>, args: Value| {
        tool.provenance(&args)
            .and_then(|source| source.reference)
            .expect("a source")
    };
    assert_eq!(named(bash_tool(), json!({ "command": "ls -l" })), "ls -l");
    assert_eq!(named(bash_tool(), json!({ "op": "read" })), "read default");
    assert_eq!(
        named(jobs_tool(), json!({ "op": "wait", "id": "job-2" })),
        "job job-2"
    );
    assert_eq!(
        named(terminal_tool(), json!({ "op": "read" })),
        "terminal default"
    );
    assert_eq!(
        named(batch_exec_tool(Vec::new()), json!({ "code": "" })),
        "batch_exec"
    );
}
