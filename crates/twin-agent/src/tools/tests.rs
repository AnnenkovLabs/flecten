use std::fs;

use fl_base::Abort;
use fl_base::testing::{TempDir, temp_dir};
use fl_events::ToolCall;
use fl_exec::{SandboxKind, detect_sandbox};
use fl_ports::testing::MemoryReads;
use serde_json::json;

use super::*;
use crate::toolkit::Toolkit;
use crate::workspace::WorkspaceOptions;

fn tool_set() -> TwinToolSet {
    TwinToolSet {
        bash: fl_tools_shell::bash_tool(),
        read: fl_tools_fs::read_tool(false),
        media_read: fl_tools_fs::media_read_tool(),
        grep: fl_tools_fs::grep_tool(),
        glob: fl_tools_fs::glob_tool(),
    }
}

/// A project with a protected file, a denied folder and a file next to it.
fn project() -> TempDir {
    let root = temp_dir();
    fs::create_dir_all(root.join("project/private")).unwrap();
    fs::write(root.join("project/app.ts"), "export const answer = 42;\n").unwrap();
    fs::write(root.join("project/.env"), "TOKEN=marker-in-env\n").unwrap();
    fs::write(root.join("project/private/plan.md"), "marker-in-plan\n").unwrap();
    fs::write(root.join("outside.txt"), "marker-outside\n").unwrap();
    root
}

fn workspace(root: &Path, confinement: SandboxKind) -> TwinWorkspace {
    TwinWorkspace::open(WorkspaceOptions {
        cwd: root.join("project"),
        desk: root.join("project/.flecten/twin/chat"),
        roots: Vec::new(),
        network: false,
        denied: vec![root.join("project/private")],
        env_allowlist: Vec::new(),
        confinement,
    })
    .unwrap()
}

struct Desk(Toolkit);

impl Desk {
    fn new(workspace: &TwinWorkspace) -> Self {
        let reads = Arc::new(MemoryReads::default());
        Self(Toolkit::new(&tool_set(), workspace, reads, Vec::new()))
    }

    fn names(&self) -> Vec<String> {
        self.0.specs().into_iter().map(|spec| spec.name).collect()
    }

    async fn run(&self, name: &str, args: Value) -> ToolResult {
        let call = ToolCall {
            id: "1".to_owned(),
            name: name.to_owned(),
            args,
            extra_content: None,
        };
        self.0
            .run(&call, &(Arc::new(|_| {}) as _), &Abort::new())
            .await
    }
}

#[tokio::test]
async fn without_a_sandbox_only_file_tools_exist_and_they_keep_the_limits() {
    let root = project();
    let desk = Desk::new(&workspace(&root, SandboxKind::None));
    assert_eq!(desk.names(), ["read", "media_read", "grep", "glob"]);
    let read = |path: &str| desk.run("read", json!({ "path": path }));
    assert!(read("app.ts").await.output.contains("42"));
    assert!(!read(".env").await.ok);
    assert!(!read("private/plan.md").await.ok);
    assert!(!read(&root.join("outside.txt").to_string_lossy()).await.ok);
    // A search starts at an allowed folder and still must not show what lies below it.
    let found = desk
        .run("grep", json!({ "pattern": "marker|answer" }))
        .await;
    assert!(found.output.contains("answer"), "{found:?}");
    assert!(!found.output.contains("marker"), "{found:?}");
}

#[tokio::test]
async fn the_shell_reads_the_project_and_writes_only_to_the_desk() {
    let kind = detect_sandbox().kind;
    if kind == SandboxKind::None {
        return;
    }
    let root = project();
    let desk = Desk::new(&workspace(&root, kind));
    assert_eq!(desk.names(), ["bash", "read", "media_read"]);
    let shell = |command: &str| desk.run("bash", json!({ "command": command }));
    assert!(shell("cat app.ts").await.output.contains("42"));
    let changed = shell("echo changed > app.ts; cat app.ts").await;
    assert!(changed.output.contains("42"), "{changed:?}");
    let hidden = shell("cat .env private/plan.md 2>&1").await;
    assert!(!hidden.output.contains("marker"), "{hidden:?}");
    let note = shell("echo seen > \"$TWIN_DESK/notes.md\"; cat \"$TWIN_DESK/notes.md\"").await;
    assert!(note.output.contains("seen"), "{note:?}");
    let host = format!("kill -0 {} 2>&1 || echo unreachable", std::process::id());
    assert!(shell(&host).await.output.contains("unreachable"));
}

#[test]
fn the_same_place_gives_an_equal_workspace() {
    let root = project();
    let first = workspace(&root, SandboxKind::Bubblewrap);
    assert_eq!(first, workspace(&root, SandboxKind::Bubblewrap));
    assert_ne!(first, workspace(&root, SandboxKind::None));
    assert!(first.sandbox.as_ref().unwrap().isolated);
    assert!(!first.has_browser(), "offline there are no pages to open");
}
