//! Modules inside conversations.

use std::sync::atomic::Ordering;

use fl_base::Abort;
use fl_config::McpServerConfig;
use fl_events::{Message, UserMessage};
use fl_ports::ModuleSessionPort;
use fl_proto::hooks::HookName;
use fl_proto::modules::{ModuleChange, ModuleReference};
use serde_json::{Value, json};

use crate::support::{Workspace, write};

const MEASURE: &str = "mcp_module_studio__runtime_measure";

fn studio() -> Value {
    json!({
        "instructions": ["instructions.md"],
        "resources": [{ "id": "guide", "path": "guide.md", "description": "Trailer guide" }],
        "runtime": { "entry": "runtime.mjs", "readOnlyTools": [] },
        "hooks": { "preToolUse": [{ "command": "check", "matcher": { "tool": "read" } }] },
    })
}

async fn add_studio(workspace: &Workspace, extras: Value) -> String {
    let files = [
        ("instructions.md", "STUDIO_V1"),
        ("guide.md", "Show visual proof."),
        ("runtime.mjs", "export default () => {}"),
    ];
    workspace.add("studio", extras, &files).await
}

fn fork_of(reference: ModuleReference) -> Vec<Message> {
    let references = Some(vec![reference]);
    let message = UserMessage {
        module_references: references,
        ..UserMessage::default()
    };
    vec![Message::User(Box::new(message))]
}

#[tokio::test]
async fn a_chat_activates_a_module_uses_its_tools_and_guides_and_lets_it_go() {
    let workspace = Workspace::new();
    let revision = add_studio(&workspace, studio()).await;
    let runtime = workspace.runtime();
    let listed = workspace
        .tool("chat", json!({ "operation": "list" }))
        .await
        .unwrap();
    assert!(listed.output.contains("\"name\": \"studio\"") && !listed.output.contains("STUDIO"));

    let active = workspace.activate("chat", "studio").await.unwrap();
    let expected = format!(
        "## Module: studio\n\nVersion: 1.0.0\nRevision: {revision}\n\nSTUDIO_V1\n\n\
         ### Server instructions: module_studio__runtime\n\nMeasure first.\n\n### Connections\n\n\
         - module_studio__runtime: ready\n\n### Resources\n\n- guide: Trailer guide\n\n\
         ### Tools\n\n- {MEASURE}: A tool for tests."
    );
    assert!(active.output.ends_with(&expected), "{}", active.output);
    assert_eq!(
        active.data.unwrap()["moduleReferences"][0]["requested"],
        true
    );
    assert_eq!(workspace.active("chat").await, ["studio"]);
    assert!(workspace.active("other").await.is_empty());

    let McpServerConfig::Stdio(server) = workspace.servers.started.lock().unwrap()[0].1.clone()
    else {
        panic!("the runtime is a process");
    };
    let root = &server.env["FLECTEN_MODULE_ROOT"];
    assert_ne!(*root, workspace.folder("studio").to_string_lossy());
    assert_eq!(server.cwd.as_ref(), Some(root));
    assert_eq!(
        server.env["FLECTEN_WORKSPACE"],
        workspace.cwd.to_string_lossy()
    );
    assert_eq!(server.env["FLECTEN_MODULE_NAME"], "studio");
    let hook = &runtime.hooks("chat")[&HookName::PreToolUse][0];
    assert_eq!(
        hook.configuration.env.as_ref().unwrap()["FLECTEN_MODULE_ROOT"],
        *root
    );

    let tool = json!({
        "operation": "call", "name": "studio", "tool": MEASURE, "arguments": { "seconds": 2 },
    });
    let called = workspace.tool("chat", tool).await.unwrap();
    assert_eq!(called.output, "48 frames");
    assert_eq!(called.data.unwrap()["readOnly"], false);
    let read = json!({ "operation": "read", "name": "studio", "resource": "guide" });
    let read = workspace.tool("chat", read).await.unwrap();
    assert!(read.output.contains("Show visual proof."));
    assert_eq!(
        read.provenance.unwrap().reference.unwrap(),
        "module:studio/guide"
    );

    let off = json!({ "operation": "deactivate", "name": "studio" });
    workspace.tool("chat", off).await.unwrap();
    assert_eq!(
        *workspace.servers.closed.lock().unwrap(),
        ["module_studio__runtime"]
    );
    assert!(!std::path::Path::new(root).exists());
    let gone = json!({ "operation": "tools", "name": "studio" });
    let error = workspace.tool("chat", gone).await.unwrap_err();
    assert_eq!(error.message, "Module studio is not active in this session");
}

#[tokio::test]
async fn a_broken_revision_keeps_the_last_one_that_worked_and_is_not_tried_again() {
    let workspace = Workspace::new();
    let first = add_studio(&workspace, studio()).await;
    let runtime = workspace.runtime();
    let root = workspace.folder("studio");
    let path = root.to_string_lossy().into_owned();
    let development = ModuleChange::Development {
        path,
        enabled: true,
    };
    workspace.modules.change(development).await.unwrap();
    workspace.activate("chat", "studio").await.unwrap();

    write(&root.join("runtime.mjs"), "broken");
    workspace
        .servers
        .broken
        .lock()
        .unwrap()
        .insert("studio".into());
    workspace.reread().await;
    let turn = runtime
        .before_turn("chat", &[], Abort::new())
        .await
        .unwrap()
        .unwrap();
    assert!(
        turn.text
            .contains("## Unavailable modules\n\nmodule_studio__runtime: BAD_GENERATION")
    );
    assert_eq!(turn.references[0].revision, first);
    let history = fork_of(turn.references[0].clone());
    assert!(
        runtime
            .before_turn("chat", &history, Abort::new())
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(workspace.servers.started.lock().unwrap().len(), 2);

    workspace.servers.broken.lock().unwrap().clear();
    write(&root.join("runtime.mjs"), "works again");
    workspace.reread().await;
    let turn = runtime
        .before_turn("chat", &history, Abort::new())
        .await
        .unwrap()
        .unwrap();
    assert_ne!(turn.references[0].revision, first);
    assert!(!turn.text.contains("Unavailable"));
}

#[tokio::test]
async fn dependencies_load_first_and_stay_while_something_needs_them() {
    let workspace = Workspace::new();
    workspace
        .add(
            "guide",
            json!({ "instructions": ["guide.md"] }),
            &[("guide.md", "BASE")],
        )
        .await;
    add_studio(&workspace, json!({ "requires": ["guide"] })).await;
    let text = workspace.activate("chat", "studio").await.unwrap().output;
    assert!(text.find("## Module: guide").unwrap() < text.find("## Module: studio").unwrap());
    assert_eq!(workspace.active("chat").await, ["guide", "studio"]);
    let off = json!({ "operation": "deactivate", "name": "guide" });
    let error = workspace.tool("chat", off).await.unwrap_err();
    assert!(
        error
            .message
            .starts_with("Module guide is required by an active module.")
    );

    add_studio(
        &workspace,
        json!({ "requires": ["guide"], "conflicts": ["guide"] }),
    )
    .await;
    let turn = workspace
        .runtime()
        .before_turn("chat", &[], Abort::new())
        .await
        .unwrap()
        .unwrap();
    assert!(turn.text.contains("Module conflict: studio and guide"));
    assert!(workspace.active("chat").await.is_empty());
}

#[tokio::test]
async fn an_unavailable_module_does_not_block_the_others_and_comes_back() {
    let workspace = Workspace::new();
    for name in ["first", "second", "third"] {
        workspace.add(name, json!({}), &[]).await;
    }
    workspace.activate("chat", "first").await.unwrap();
    workspace.activate("chat", "second").await.unwrap();
    let path = workspace.folder("first").to_string_lossy().into_owned();
    let enable = |enabled| ModuleChange::Enable {
        path: path.clone(),
        enabled,
        revision: None,
    };
    workspace.modules.change(enable(false)).await.unwrap();
    let text = workspace.activate("chat", "third").await.unwrap().output;
    assert!(text.contains("Module first is unavailable, disabled or needs trust review"));
    assert_eq!(workspace.active("chat").await, ["second", "third"]);
    workspace.modules.change(enable(true)).await.unwrap();
    workspace
        .runtime()
        .prepare("chat", &[], Abort::new())
        .await
        .unwrap();
    assert_eq!(workspace.active("chat").await, ["first", "second", "third"]);
    let error = workspace.activate("chat", "unknown").await.unwrap_err();
    assert!(error.message.starts_with("Module unknown is unavailable"));
}

#[tokio::test]
async fn a_reopened_chat_and_a_fork_load_their_modules_again() {
    let workspace = Workspace::new();
    add_studio(&workspace, studio()).await;
    workspace.activate("chat", "studio").await.unwrap();
    let runtime = workspace.runtime();
    let state = runtime.state(Some("chat")).await.unwrap();
    runtime.close("chat").await.unwrap();
    assert!(workspace.active("chat").await.is_empty());
    runtime.prepare("chat", &[], Abort::new()).await.unwrap();
    assert_eq!(workspace.active("chat").await, ["studio"]);

    let history = fork_of(state.active[0].clone());
    runtime
        .prepare("fork", &history, Abort::new())
        .await
        .unwrap();
    assert_eq!(workspace.active("fork").await, ["studio"]);
    assert!(
        runtime
            .before_turn("fork", &history, Abort::new())
            .await
            .unwrap()
            .is_none()
    );

    workspace.runtime().dispose().await;
    assert_eq!(workspace.servers.closed.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn a_fork_keeps_its_modules_when_something_else_comes_before_its_history() {
    let workspace = Workspace::new();
    add_studio(&workspace, studio()).await;
    workspace.activate("chat", "studio").await.unwrap();
    let runtime = workspace.runtime();
    let state = runtime.state(Some("chat")).await.unwrap();
    workspace.add("page", json!({}), &[]).await;
    workspace.activate("fork", "page").await.unwrap();
    assert_eq!(workspace.active("fork").await, ["page"]);
    let history = fork_of(state.active[0].clone());
    for _ in 0..2 {
        runtime
            .prepare("fork", &history, Abort::new())
            .await
            .unwrap();
        assert_eq!(workspace.active("fork").await, ["studio", "page"]);
        runtime.close("fork").await.unwrap();
    }
}

#[tokio::test]
async fn the_chats_of_a_conversation_share_its_modules_until_the_last_one_closes() {
    let workspace = Workspace::new();
    add_studio(&workspace, studio()).await;
    let runtime = workspace.runtime();
    runtime.share_session("talker", "worker").await.unwrap();
    workspace.activate("worker", "studio").await.unwrap();
    assert_eq!(workspace.active("talker").await, ["studio"]);
    let error = runtime.share_session("other", "worker").await.unwrap_err();
    assert_eq!(
        error.message,
        "A module session already belongs to another conversation"
    );
    let error = runtime.share_session("other", "talker").await.unwrap_err();
    assert_eq!(
        error.message,
        "Share module sessions before activating their runtimes"
    );
    runtime.close("worker").await.unwrap();
    assert_eq!(workspace.active("talker").await, ["studio"]);
    runtime.close("talker").await.unwrap();
    assert_eq!(workspace.servers.closed.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn nothing_of_a_module_runs_without_trust() {
    let workspace = Workspace::new();
    add_studio(&workspace, studio()).await;
    workspace.trusted.store(false, Ordering::Relaxed);
    let error = workspace.activate("chat", "studio").await.unwrap_err();
    assert_eq!(
        error.message,
        "Accept project trust before activating modules"
    );
    let runtime = workspace.runtime();
    assert!(
        runtime
            .before_turn("chat", &[], Abort::new())
            .await
            .unwrap()
            .is_none()
    );

    workspace.trusted.store(true, Ordering::Relaxed);
    workspace.activate("chat", "studio").await.unwrap();
    write(
        &workspace.folder("studio").join("runtime.mjs"),
        "not reviewed",
    );
    workspace.reread().await;
    assert!(runtime.hooks("chat").is_empty());
    let tools = json!({ "operation": "tools", "name": "studio" });
    let error = workspace.tool("chat", tools).await.unwrap_err();
    assert_eq!(
        error.message,
        "Module studio is no longer trusted or enabled"
    );
    let turn = runtime
        .before_turn("chat", &[], Abort::new())
        .await
        .unwrap()
        .unwrap();
    assert!(turn.text.contains("needs trust review") && turn.references.is_empty());
}

#[tokio::test]
async fn instructions_have_a_budget_and_declared_tools_count_as_reading() {
    let workspace = Workspace::new();
    let mut extras = studio();
    extras["runtime"]["readOnlyTools"] = json!([MEASURE]);
    add_studio(&workspace, extras).await;
    let long = "long ".repeat(12_000);
    let guide = json!({ "instructions": ["a.md"] });
    workspace.add("large", guide, &[("a.md", &long)]).await;
    let error = workspace.activate("chat", "large").await.unwrap_err();
    assert_eq!(
        error.message,
        "Module instructions exceed the 32000 character session budget. Move detailed guides to resources."
    );
    workspace.activate("chat", "studio").await.unwrap();
    let call = json!({ "operation": "call", "name": "studio", "tool": MEASURE, "arguments": {} });
    assert_eq!(
        workspace.tool("chat", call).await.unwrap().data.unwrap()["readOnly"],
        true
    );
}

#[tokio::test]
async fn each_operation_takes_only_its_own_fields() {
    let workspace = Workspace::new();
    let tool = workspace.runtime().tool();
    let issues = |args| tool.refine(args).unwrap_err();
    assert_eq!(
        issues(json!({ "operation": "activate" }))[0].message,
        "Required"
    );
    let unknown = issues(json!({ "operation": "status", "name": "studio" }));
    assert_eq!(unknown[0].unknown_keys, ["name"]);
    assert_eq!(
        issues(json!({ "operation": "activate", "name": "Not An Id" })).len(),
        1
    );
    assert!(tool.spec().mutating);
    assert!(!workspace.runtime().inspection_tool().spec().mutating);
}
