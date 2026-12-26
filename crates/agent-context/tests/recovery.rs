use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_agent_context::{CompactionRequest, compact_context_if_needed};
use fl_base::BoxFuture;
use fl_base::testing::temp_dir;
use fl_ports::{MemoryAccess, SandboxDecision, SandboxPolicy};
use serde_json::{Value, json};

use crate::support::{Bench, answer, bench, long_page, output, person};

/// Closes every file with `private` in its name.
struct Closed;

impl SandboxPolicy for Closed {
    fn workspace_root(&self) -> &Path {
        Path::new("/")
    }
    fn allow_network(&self) -> bool {
        false
    }
    fn env_allowlist(&self) -> &[String] {
        &[]
    }
    fn external_paths(&self) -> &[PathBuf] {
        &[]
    }
    fn with_external_paths(&self, _: &[PathBuf]) -> Arc<dyn SandboxPolicy> {
        Arc::new(Self)
    }
    fn check_read<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, SandboxDecision> {
        let allowed = !path.to_string_lossy().contains("private");
        Box::pin(async move { decision(allowed) })
    }
    fn check_write<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, SandboxDecision> {
        Box::pin(async { decision(false) })
    }
    fn check_memory(&self, _: MemoryAccess) -> BoxFuture<'_, SandboxDecision> {
        Box::pin(async { decision(false) })
    }
    fn check_shell(&self, _: &str, _: Option<&Path>) -> SandboxDecision {
        decision(false)
    }
    fn check_network(&self, _: &str) -> SandboxDecision {
        decision(false)
    }
}

fn decision(allowed: bool) -> SandboxDecision {
    SandboxDecision {
        allowed,
        reason: String::new(),
    }
}

/// A finished page whose agent kept `lists` as its checklist, then a new request.
fn chat(folder: &Path, lists: &[Value]) -> Bench {
    let mut messages = long_page(3, 2_000);
    messages.push(answer("", &[("p", "plan_submit", json!({}))]));
    messages.push(output("p", "plan_submit", "Approved."));
    for (at, list) in lists.iter().enumerate() {
        let id = format!("t{at}");
        messages.push(answer("", &[(&id, "todo", list.clone())]));
        messages.push(output(&id, "todo", &format!("- [ ] checklist {at}")));
    }
    messages.extend([answer("Ready.", &[]), person("Go on.")]);
    let mut chat = bench(folder, 100_000, messages);
    chat.request(CompactionRequest::default());
    chat
}

fn with_plan(chat: &mut Bench) {
    let session = chat.options.tool_context.session_id.to_string();
    let plan = |id: &str, session: &str| (id == session).then(|| "plan.md".to_owned());
    chat.options.approved_plan = Some(Arc::new(move |id| plan(id, &session)));
}

#[tokio::test]
async fn the_checklist_and_the_open_files_come_back() {
    let folder = temp_dir();
    let write = |name: &str, text: &str| {
        let path = folder.join(name);
        std::fs::write(&path, text).unwrap();
        path.to_string_lossy().into_owned()
    };
    let long: String = (1..=130).map(|n| format!("row {n}\r\n")).collect();
    let files = [
        write(
            "a.rs",
            &format!("\u{feff}let key = \"hunter2-secret\";\n{long}"),
        ),
        write("private.rs", "closed text"),
        write("raw.bin", "a\0b"),
        write("empty.rs", ""),
    ];
    let mut chat = chat(&folder, &[json!({"items": []})]);
    let context = &mut chat.options.tool_context;
    context.secrets = Arc::new(vec!["hunter2-secret".to_owned()]);
    for path in &files {
        context.reads.record(path, "");
    }
    context.boundary.sandbox = Some(Arc::new(Closed));
    compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();

    let text = chat.text(0);
    let place =
        text.find("\n\n## Restored Working Set\n\n### Active Todo List\n\n- [ ] checklist 0");
    assert!(place.is_some(), "{text}");
    assert!(text.contains("### Recently Active Files (Restored After Compaction)\n\n"));
    assert!(
        text.contains("a.rs")
            && text.contains("\n1: let key = ")
            && text.contains("2: row 1\n3: row 2\n")
    );
    assert!(text.contains("[... 12 more lines; use read with offset=121]"));
    assert!(!text.contains("hunter2-secret") && text.contains("[redacted]"));
    for other in ["closed text", "raw.bin", "empty.rs"] {
        assert!(!text.contains(other), "{other}");
    }
}

#[tokio::test]
async fn the_approved_plan_stays_until_every_step_is_closed() {
    let step = |text: &str, status: &str| json!({"content": text, "status": status});
    let open = json!({"items": [step("one", "pending"), step("two", "in_progress")]});
    let half = json!({"items": [step("one", "completed")]});
    let rest = json!({"todos": [{"step": "two", "status": "cancelled"}]});
    let folder = temp_dir();
    std::fs::write(folder.join("plan.md"), "1. Write the lexer.\n").unwrap();
    let cases = [
        (vec![], true),
        (vec![open.clone()], true),
        // The second step was left out of the update, so it is still open.
        (vec![open.clone(), half.clone()], true),
        (vec![open.clone(), half.clone(), rest], false),
        (vec![open, half, json!({"op": "clear"})], true),
    ];
    for (lists, carried) in cases {
        let mut chat = chat(&folder, &lists);
        with_plan(&mut chat);
        compact_context_if_needed(&chat.history, &chat.options)
            .await
            .unwrap();
        let text = chat.text(0);
        assert_eq!(text.contains("1. Write the lexer."), carried, "{lists:?}");
        assert_eq!(text.contains("plan.md"), carried);
    }

    std::fs::remove_file(folder.join("plan.md")).unwrap();
    let mut chat = chat(&folder, &[]);
    with_plan(&mut chat);
    compact_context_if_needed(&chat.history, &chat.options)
        .await
        .unwrap();
    assert!(chat.text(0).contains("plan.md"));
}
