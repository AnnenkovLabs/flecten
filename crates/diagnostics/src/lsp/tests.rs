use super::*;

const SERVER: &str = r#"
require("fs").writeFileSync("pid", String(process.pid));
let buffer = Buffer.alloc(0);
const send = (message) => {
  const body = JSON.stringify({ jsonrpc: "2.0", ...message });
  process.stdout.write(`Content-Length: ${Buffer.byteLength(body)}\r\n\r\n${body}`);
};
process.stdin.on("data", (chunk) => {
  buffer = Buffer.concat([buffer, chunk]);
  for (;;) {
    const end = buffer.indexOf("\r\n\r\n");
    if (end < 0) return;
    const length = Number(/content-length: *(\d+)/i.exec(buffer.subarray(0, end))[1]);
    if (buffer.length < end + 4 + length) return;
    const message = JSON.parse(buffer.subarray(end + 4, end + 4 + length));
    buffer = buffer.subarray(end + 4 + length);
    if (message.method === "initialize") send({ id: message.id, result: { capabilities: {} } });
    if (!/did(Open|Change)$/.test(message.method)) continue;
    const at = (line, character) => ({ start: { line, character } });
    send({ method: "textDocument/publishDiagnostics", params: {
      uri: message.params.textDocument.uri,
      diagnostics: [
        { range: at(2, 4), severity: 2, code: "W1", message: "a warning" },
        { range: at(4, 1), severity: 1, code: "E1", message: "real type error" },
      ],
    } });
  }
});
"#;

#[tokio::test]
async fn a_server_tells_its_errors_and_ends_with_the_client() {
    let Some(node) = ["node", "bun"]
        .iter()
        .find_map(|name| fl_base::env::which(name))
    else {
        return;
    };
    let dir = fl_base::testing::temp_dir();
    std::fs::write(dir.join("server.cjs"), SERVER).unwrap();
    let spec = LspServerSpec {
        root: std::path::PathBuf::new(),
        id: "mock",
        language_id: "python",
        command: vec![node.into_os_string(), "server.cjs".into()],
        environment: None,
    };
    let client = LspClient::new(&dir, spec);
    let file = dir.join("sample.py");
    let text = ("python", "x = 1\n".to_owned());
    let check = client
        .clone()
        .check(file.clone(), text, false, false, Abort::new());
    let found = check.await.unwrap();
    let expected = DiagnosticItem {
        file: file.to_string_lossy().into_owned(),
        line: 5,
        column: 2,
        severity: Some(DiagnosticSeverity::Error),
        code: Some("E1".into()),
        source: Some("mock".into()),
        message: "real type error".into(),
    };
    assert_eq!(found, [expected]);
    let process = std::fs::read_to_string(dir.join("pid")).unwrap();
    client.dispose().await;
    let process = PathBuf::from(format!("/proc/{process}"));
    for _ in 0..200 {
        if !process.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the server still runs");
}
