//! A server of its own is needed here: a script stands for `tsserver` of the project.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, codes};
use fl_diagnostics::DiagnosticsService;
use fl_ports::FileDiagnostics;

/// Reports one error for each `bad` in the text of the file it opened last.
const SERVER: &str = r#"
let text = "", buffer = "";
process.stdin.on("data", (chunk) => {
  buffer += chunk;
  let end;
  while ((end = buffer.indexOf("\n")) >= 0) {
    const request = JSON.parse(buffer.slice(0, end));
    buffer = buffer.slice(end + 1);
    if (request.command === "open") text = request.arguments.fileContent;
    if (request.command === "exit") process.exit(0);
    if (!request.command.endsWith("Sync")) continue;
    const found = request.command.startsWith("semantic") ? text.split("bad").length - 1 : 0;
    const body = Array.from({ length: found }, (_, index) => ({
      category: "error", code: 1, text: `bad ${index}`, start: { line: 1, offset: 1 },
    }));
    const out = JSON.stringify({ type: "response", request_seq: request.seq, success: true, body });
    process.stdout.write(`Content-Length: ${Buffer.byteLength(out)}\r\n\r\n${out}`);
  }
});
"#;

#[tokio::test]
async fn only_errors_the_edit_brought_arrive_later() {
    if fl_base::env::which("node").is_none() && fl_base::env::which("bun").is_none() {
        return;
    }
    let dir = fl_base::testing::temp_dir();
    let cwd: &std::path::Path = &dir;
    let lib = cwd.join("node_modules/typescript/lib");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("tsserver.js"), SERVER).unwrap();
    std::fs::write(cwd.join("tsconfig.json"), "{}").unwrap();
    let paths: [PathBuf; 1] = [cwd.join("a.ts")];
    std::fs::write(&paths[0], "// bad\n").unwrap();

    let service = DiagnosticsService::new(cwd, Arc::new(|| true));
    let before = service.before_write(&paths, Abort::new()).await.unwrap();
    std::fs::write(&paths[0], "// bad bad\n").unwrap();
    service
        .after_write(&paths, before, Abort::new())
        .await
        .unwrap();
    let mut pending = Vec::new();
    for _ in 0..200 {
        pending = service.drain_pending();
        if !pending.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let messages: Vec<_> = pending.iter().map(|item| item.message.as_str()).collect();
    assert_eq!(messages, ["bad 1"]);
    service.dispose().await;
}

#[tokio::test]
async fn a_file_without_a_server_is_no_empty_answer() {
    let dir = fl_base::testing::temp_dir();
    let cwd: &std::path::Path = &dir;
    let file = cwd.join("note.txt");
    std::fs::write(&file, "text\n").unwrap();
    let service = DiagnosticsService::new(cwd, Arc::new(|| true));
    let answer = service
        .query_lsp(
            &file,
            "textDocument/hover",
            Default::default(),
            Abort::new(),
        )
        .await;
    assert_eq!(answer.unwrap_err().code, codes::NOT_FOUND);
    service.dispose().await;
}
