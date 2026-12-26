//! What the model learns from a question to the person and from a language server.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fl_base::json::JsonObject;
use fl_base::testing::temp_dir;
use fl_base::{Abort, BoxFuture, Result};
use fl_events::ToolResult;
use fl_ports::testing::tool_context;
use fl_ports::{
    DiagnosticItem, DiagnosticSnapshot, FileDiagnostics, QuestionGate, Tool, ToolContext,
};
use fl_proto::question::{PendingQuestion, QuestionPrompt, QuestionResolution};
use fl_tools_session::{ask_tool, lsp_tool};
use serde_json::{Value, json};

/// Resolves every question the same way.
struct Desk {
    resolution: Value,
    asked: Mutex<Vec<QuestionPrompt>>,
}

impl QuestionGate for Desk {
    fn ask(
        &self,
        prompt: QuestionPrompt,
        _: Abort,
    ) -> BoxFuture<'static, Result<QuestionResolution>> {
        let mut resolution = self.resolution.clone();
        resolution["id"] = prompt.id.clone().into();
        self.asked.lock().unwrap().push(prompt);
        Box::pin(async move { Ok(serde_json::from_value(resolution)?) })
    }
    fn ask_background(&self, prompt: QuestionPrompt) -> Option<PendingQuestion> {
        let pending = json!({
            "id": prompt.id, "createdAt": 0, "background": true,
            "questions": prompt.questions,
        });
        self.asked.lock().unwrap().push(prompt);
        Some(serde_json::from_value(pending).expect("a question"))
    }
}

async fn run(tool: Arc<dyn Tool>, args: Value, context: &ToolContext) -> ToolResult {
    let args = tool.refine(args).expect("arguments");
    tool.execute(args, context.clone())
        .await
        .expect("the tool ran")
}

#[tokio::test]
async fn the_answer_of_the_person_or_the_lack_of_one_is_told() {
    let dir = temp_dir();
    let args = json!({ "questions": [{
        "id": "release", "header": "Release", "question": "Release now?",
        "options": [{ "label": "Ship (Recommended)" }, { "label": "Wait" }], "allowCustom": false,
    }] });
    for (resolution, ok, said) in [
        (
            json!({ "status": "answered", "answers": [{ "id": "release", "values": ["Ship (Recommended)"] }] }),
            true,
            "Release (Release now?): Ship",
        ),
        (
            json!({ "status": "dismissed", "answers": [], "note": "Use defaults" }),
            false,
            "User dismissed the question with note: Use defaults",
        ),
        (
            json!({ "status": "aborted", "answers": [] }),
            false,
            "Question cancelled",
        ),
    ] {
        let status = resolution["status"].clone();
        let desk = Arc::new(Desk {
            resolution,
            asked: Mutex::default(),
        });
        let mut context = tool_context(&dir);
        context.questions = Some(desk.clone());
        context.call_id = Some("c1".into());
        let result = run(ask_tool(), args.clone(), &context).await;
        let text = format!("{}{}", result.output, result.error.unwrap_or_default());
        assert_eq!(result.ok, ok);
        assert!(text.contains(said), "{text}");
        let data = result.data.expect("data");
        assert_eq!(
            (&data["kind"], &data["status"]),
            (&json!("question"), &status)
        );
        assert_eq!(desk.asked.lock().unwrap()[0].call_id.as_deref(), Some("c1"));
    }
    let nobody = run(ask_tool(), args.clone(), &tool_context(&dir)).await;
    assert!(
        !nobody.ok
            && nobody
                .error
                .is_some_and(|error| error.contains("unavailable"))
    );

    let desk = Arc::new(Desk {
        resolution: Value::Null,
        asked: Mutex::default(),
    });
    let mut context = tool_context(&dir);
    context.questions = Some(desk.clone());
    let mut later = args;
    later["background"] = true.into();
    let posted = run(ask_tool(), later, &context).await;
    assert!(
        posted.ok && posted.output.contains("background"),
        "{}",
        posted.output
    );
    let data = posted.data.expect("data");
    assert_eq!(
        (&data["status"], &data["background"]),
        (&json!("pending"), &json!(true))
    );
    assert_eq!(desk.asked.lock().unwrap()[0].background, Some(true));
}

/// A language server that knows one symbol.
struct Server {
    file: PathBuf,
}

impl FileDiagnostics for Server {
    fn before_write<'a>(
        &'a self,
        _: &'a [PathBuf],
        _: Abort,
    ) -> BoxFuture<'a, Result<DiagnosticSnapshot>> {
        Box::pin(async { Ok(DiagnosticSnapshot::new()) })
    }
    fn after_write<'a>(
        &'a self,
        _: &'a [PathBuf],
        _: DiagnosticSnapshot,
        _: Abort,
    ) -> BoxFuture<'a, Result<Vec<DiagnosticItem>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn drain_pending(&self) -> Vec<DiagnosticItem> {
        Vec::new()
    }
    fn warmup(&self, _: &[PathBuf]) {}
    fn inspect_file<'a>(
        &'a self,
        file: &'a Path,
        _: bool,
        _: Abort,
    ) -> BoxFuture<'a, Result<Option<Vec<DiagnosticItem>>>> {
        let item = json!({
            "file": file, "line": 1, "column": 7, "severity": "warning", "code": "6133", "message": "unused",
        });
        Box::pin(async move { Ok(Some(vec![serde_json::from_value(item)?])) })
    }
    fn query_lsp<'a>(
        &'a self,
        _: &'a Path,
        method: &'a str,
        params: JsonObject,
        _: Abort,
    ) -> BoxFuture<'a, Result<Value>> {
        assert_eq!(params["position"], json!({ "line": 0, "character": 13 }));
        let uri = url::Url::from_file_path(&self.file).expect("an address");
        let start = json!({ "line": 0, "character": 13 });
        let answer = match method {
            "textDocument/definition" => {
                json!([{ "uri": uri.as_str(), "range": { "start": start } }])
            }
            _ => json!({ "contents": { "value": "const target: number" } }),
        };
        Box::pin(async move { Ok(answer) })
    }
    fn dispose(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

#[tokio::test]
async fn a_language_server_answers_by_the_name_of_a_symbol() {
    let dir = temp_dir();
    let file = dir.join("mod.ts");
    std::fs::write(&file, "export const target = 123;\n").expect("a file");
    let mut context = tool_context(&dir);
    context.diagnostics = Some(Arc::new(Server { file }));
    let asked = |op: &str| json!({ "op": op, "path": "mod.ts", "symbol": "target" });
    let definition = run(lsp_tool(), asked("definition"), &context).await;
    let data = definition.data.expect("data");
    assert_eq!(
        (&data["kind"], &data["op"]),
        (&json!("lsp"), &json!("definition"))
    );
    let place = &data["locations"][0];
    let place = (&place["path"], &place["line"], &place["column"]);
    assert_eq!(place, (&json!("mod.ts"), &json!(1), &json!(14)));
    let hover = run(lsp_tool(), asked("hover"), &context).await;
    assert!(
        hover.output.contains("const target: number"),
        "{}",
        hover.output
    );
    let problems = json!({ "op": "diagnostics", "path": "mod.ts" });
    let problems = run(lsp_tool(), problems, &context).await;
    assert_eq!(problems.output, "- [warning] line 1:7 [6133]: unused");
}
