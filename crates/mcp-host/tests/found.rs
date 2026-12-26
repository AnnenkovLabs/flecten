use std::path::Path;

use fl_base::testing::temp_dir;
use fl_mcp_host::setup::{FoundApp, found_servers};
use fl_proto::mcp::{McpDraftServer, McpHostApp};
use serde_json::json;

use crate::shell::Words;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    std::fs::write(path, text).expect("file");
}

#[test]
#[cfg(target_os = "linux")]
fn the_files_of_other_programs_are_read() {
    let folder = temp_dir();
    let home = folder.join("home");
    let home = home.as_path();
    let cwd = home.join("project");
    let claude = json!({
        "mcpServers": {
            "linear": { "type": "http", "url": "https://mcp.linear.app/mcp" },
            "off": { "command": "npx", "disabled": true },
        },
        "projects": { cwd.to_string_lossy(): { "mcpServers": { "local": { "command": "npx", "args": ["-y", "a"] } } } },
    });
    write(&home.join(".claude.json"), &claude.to_string());
    write(
        &cwd.join(".mcp.json"),
        r#"{"mcpServers":{"linear":{"url":"https://other.example"}}}"#,
    );
    let reference = |id: &str| {
        json!({ "mcpServers": { id: { "command": "x", "env": { "K": "${HOME}" } } } }).to_string()
    };
    write(&home.join(".gemini/settings.json"), &reference("own"));
    write(&cwd.join(".cursor/mcp.json"), &reference("repo"));
    write(
        &home.join(".codex/config.toml"),
        "[mcp_servers.db]\ncommand = \"uvx\"\nargs = [\"db\"]\nenv = { KEY = \"s3\" }\n\n[mcp_servers.no]\ncommand = \"x\"\nenabled = false\n",
    );
    write(
        &home.join(".config/Code/User/mcp.json"),
        "// user\n{\"servers\":{\"gh\":{\"url\":\"https://api.githubcopilot.com/mcp/\",},},}",
    );
    write(&home.join(".cursor/mcp.json"), "not json");

    let found = found_servers(&cwd, home, &|_| true, &Words);
    let ids = |app: &FoundApp| app.servers.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    let listed: Vec<(McpHostApp, Vec<String>)> =
        found.iter().map(|app| (app.app, ids(app))).collect();
    let names = |list: &[&str]| list.iter().map(|&name| name.to_owned()).collect::<Vec<_>>();
    assert_eq!(
        listed,
        [
            (McpHostApp::ClaudeCode, names(&["linear", "local"])),
            (McpHostApp::Codex, names(&["db"])),
            (McpHostApp::Cursor, names(&["repo"])),
            (McpHostApp::Vscode, names(&["gh"])),
            (McpHostApp::Gemini, names(&["own"])),
        ]
    );
    assert_eq!(found[0].path, home.join(".claude.json"));
    assert!(
        matches!(&found[0].servers[0].server, McpDraftServer::Remote { url, .. } if url == "https://mcp.linear.app/mcp")
    );
    assert_eq!(found[1].servers[0].fields[0].value.as_deref(), Some("s3"));
    // A project file gets no variable of this computer, a home file does.
    assert_eq!(found[2].servers[0].fields[0].value, None);
    assert!(found[4].servers[0].fields[0].value.is_some());
}
