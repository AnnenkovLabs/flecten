//! What a script can do with the tools of its session.

use std::sync::Arc;

use fl_events::ToolResult;
use fl_ports::testing::FakeTool;
use fl_ports::{Tool, ToolContext};
use fl_tools_shell::batch_exec_tool;
use serde_json::{Value, json};

use crate::support::{Direct, Place, answering, data, place};

/// `write` as far as a script sees it.
fn write_tool() -> Arc<dyn Tool> {
    answering("write", |args: Value, context: ToolContext| {
        Box::pin(async move {
            let path = args["path"].as_str().expect("a path").to_owned();
            std::fs::write(
                context.cwd.join(&path),
                args["content"].as_str().expect("a text"),
            )?;
            Ok(ToolResult {
                data: Some(json!({ "path": path })),
                ..ToolResult::ok("written".to_owned())
            })
        })
    })
}

/// Answers with its arguments.
fn echo_tool(name: &str) -> Arc<dyn Tool> {
    answering(name, |args: Value, _| {
        Box::pin(async move {
            Ok(ToolResult {
                data: Some(args),
                ..ToolResult::ok("echoed".to_owned())
            })
        })
    })
}

fn place_with_tools(tools: Vec<Arc<dyn Tool>>) -> Place {
    let mut place = place();
    place.context.tools = Some(Arc::new(Direct(tools)));
    place
}

async fn run(place: &Place, code: &str) -> ToolResult {
    let batch = batch_exec_tool(vec![write_tool(), echo_tool("lsp"), echo_tool("read")]);
    place.call(&batch, json!({ "code": code })).await
}

#[tokio::test]
async fn a_script_works_with_the_tools_of_its_session() {
    let place = place_with_tools(vec![Arc::new(FakeTool::new("demo_ping", "pong"))]);
    let code = r#"
      const files = await mapLimit(["a.txt", "b.txt"], 2, (path) => write(path, path + "\n"));
      const shell = await bash("cat a.txt b.txt");
      const ping = await callTool("demo_ping", {});
      let blocked = "";
      try { await callTool("batch_exec", { code: "return 1" }); } catch (error) { blocked = error.message; }
      let unknown = "";
      try { await callTool("constructor", {}); } catch (error) { unknown = error.message; }
      console.log("printed");
      return { count: files.length, shell: shell.output, ping: ping.output, blocked, unknown, tools: await listTools() };
    "#;
    let done = run(&place, code).await;
    assert!(done.ok, "{done:?}");
    let value = json!({
        "count": 2,
        "shell": "a.txt\nb.txt",
        "ping": "pong",
        "blocked": "Tool 'batch_exec' cannot be called recursively inside batch_exec.",
        "unknown": "Tool 'constructor' is not available in this session.",
        "tools": ["demo_ping"],
    });
    assert_eq!(data(&done, "value"), &value);
    let mut edited = data(&done, "edited").as_array().unwrap().clone();
    edited.sort_by_key(ToString::to_string);
    assert_eq!(edited, ["a.txt", "b.txt"]);
    let pretty = fl_base::json::stringify_pretty(&value);
    assert_eq!(done.output, format!("printed\n{pretty}"));
}

#[tokio::test]
async fn short_forms_become_full_arguments() {
    let place = place_with_tools(vec![echo_tool("bash")]);
    let code = r#"
      return [
        (await lsp("hover", "a.ts", 2, 17)).data,
        (await read("a.ts", 5, 10)).data,
        (await bash("ls", 900)).data,
      ];
    "#;
    let done = run(&place, code).await;
    assert_eq!(
        data(&done, "value"),
        &json!([
            { "op": "hover", "path": "a.ts", "line": 2, "column": 17 },
            { "path": "a.ts", "offset": 5, "limit": 10 },
            { "command": "ls", "timeoutMs": 900 },
        ])
    );
}

#[tokio::test]
async fn an_error_names_its_line_and_the_files_already_changed() {
    let place = place_with_tools(Vec::new());
    let code = "await write('partial.txt', 'saved');\nconst ok = 1;\nthrow new Error('boom-here');";
    let failed = run(&place, code).await;
    let error = failed.error.expect("an error");
    assert!(error.starts_with("Error at snippet line 3:"), "{error}");
    let end = "boom-here (already edited before failure: partial.txt)";
    assert!(error.ends_with(end), "{error}");
    assert_eq!(
        failed.data,
        Some(json!({ "kind": "batch_exec", "edited": ["partial.txt"] }))
    );
}

#[tokio::test]
async fn code_that_does_not_parse_points_at_the_line() {
    let place = place_with_tools(Vec::new());
    let failed = run(&place, "const a = 1;\nconst b = ;").await;
    let error = failed.error.expect("an error");
    assert!(
        error.contains("Unexpected ;") && error.contains("snippet:2:"),
        "{error}"
    );
}

#[tokio::test]
async fn saved_scripts_stay_for_later_calls() {
    let place = place_with_tools(Vec::new());
    let saved = run(
        &place,
        r#"await saveScratchTool("probe", "console.log(process.env.FLECTEN_TOOL_ARGS, await Bun.stdin.text());");"#,
    )
    .await;
    assert!(saved.ok, "{saved:?}");
    assert_eq!(
        (data(&saved, "value"), saved.output.as_str()),
        (&Value::Null, "")
    );
    let used = run(
        &place,
        r#"
          const problems = [];
          for (const name of ["../up", "gone"]) {
            try { await runScratchTool(name); } catch (error) { problems.push(error.message); }
          }
          const out = await runScratchTool("probe", { n: 7 });
          return { names: await listScratchTools(), out, problems };
        "#,
    )
    .await;
    assert_eq!(
        data(&used, "value"),
        &json!({
            "names": ["probe"],
            "out": { "stdout": "{\"n\":7} {\"n\":7}\n", "stderr": "", "exitCode": 0 },
            "problems": [
                "Invalid scratch tool name: use 1-48 alphanumeric, '-', or '_' characters.",
                "Scratch tool not found: gone",
            ],
        }),
        "{used:?}"
    );
}

#[tokio::test]
async fn the_variables_of_the_host_stay_with_the_host() {
    // Cargo sets this for every test, so no test has to change the environment of the process.
    const HOST: &str = "CARGO_MANIFEST_DIR";
    let code = format!(
        r#"
          await saveScratchTool("probe", "console.log(process.env.{HOST} ?? 'none');");
          const out = await runScratchTool("probe");
          return [process.env.{HOST} ?? "none", out.stdout.trim(), process.env.OWN ?? "none"];
        "#
    );
    let mut place = place_with_tools(Vec::new());
    place.context.env = Arc::new([("OWN".to_owned(), "yes".to_owned())].into());
    let open = run(&place, &code).await;
    assert_eq!(
        data(&open, "value"),
        &json!(["none", "none", "yes"]),
        "{open:?}"
    );
    place.allow(&["PATH", HOST]);
    let allowed = run(&place, &code).await;
    let folder = env!("CARGO_MANIFEST_DIR");
    assert_eq!(data(&allowed, "value"), &json!([folder, folder, "yes"]));
    place.context.boundary.sandbox = None;
    if place.confine() {
        let confined = run(&place, &code).await;
        assert_eq!(
            data(&confined, "value"),
            &json!(["none", "none", "yes"]),
            "{confined:?}"
        );
    }
}
