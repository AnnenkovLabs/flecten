//! What a call asks permission for.

use fl_base::schema;
use fl_events::approval::{PermissionAction as Action, PermissionRequest, ToolSafety};
use fl_ports::testing::{FakeTool, tool_context};
use fl_ports::{Tool, ToolContext, ToolSource, ToolSpec};
use fl_tool_exec::permission_request;
use serde_json::{Value, json};

use crate::support::{Chat, mutating, numbered, text};

async fn request(tool: &dyn Tool, args: Value, context: &ToolContext) -> Option<PermissionRequest> {
    let call = numbered(&[(tool.spec().name.as_str(), args)]).remove(0);
    permission_request(&call, tool, context).await.unwrap()
}

/// A tool with a schema of Flecten.
fn native(spec: &str) -> FakeTool {
    let spec = ToolSpec::parse(spec).unwrap();
    FakeTool {
        spec,
        ..FakeTool::new("", "")
    }
}

#[tokio::test]
async fn a_native_file_tool_inside_the_project_is_bounded() {
    let chat = Chat::new(Vec::new());
    let context = tool_context(&chat.root);
    let read = FakeTool::new("read", "");
    let inside = request(&read, json!({ "path": "a.txt" }), &context)
        .await
        .unwrap();
    assert_eq!(
        (inside.action, inside.safety),
        (Action::Read, Some(ToolSafety::Bounded))
    );
    assert_eq!(inside.paths, [text(&chat.root.join("a.txt"))]);
    let outside = request(&read, json!({ "path": "../a.txt" }), &context)
        .await
        .unwrap();
    assert_eq!(outside.safety, Some(ToolSafety::Unbounded));

    // The name alone proves nothing.
    let mut foreign = FakeTool::new("read", "");
    foreign.spec.source = ToolSource::Mcp;
    let foreign = request(&foreign, json!({ "path": "a.txt" }), &context)
        .await
        .unwrap();
    assert_eq!(
        (foreign.action, foreign.safety),
        (Action::Mcp, Some(ToolSafety::Unbounded))
    );
}

#[tokio::test]
async fn an_image_asks_for_its_folder_and_for_every_picture_it_reads() {
    let chat = Chat::new(Vec::new());
    let tool = native(&schema!("tools/generate_image.json"));
    let args = json!({ "prompt": "x", "images": ["a.png"], "mask": "m.png" });
    let asked = request(&tool, args, &tool_context(&chat.root))
        .await
        .unwrap();
    assert_eq!(asked.action, Action::Write);
    let paths = ["generated-images", "a.png", "m.png"].map(|name| text(&chat.root.join(name)));
    assert_eq!(asked.paths, paths);
}

#[tokio::test]
async fn a_saved_response_asks_for_the_file_it_writes() {
    let chat = Chat::new(Vec::new());
    let tool = native(&schema!("tools/browser_network.json"));
    let args = json!({ "id": 1, "saveTo": "body.json" });
    let asked = request(&tool, args, &tool_context(&chat.root))
        .await
        .unwrap();
    assert_eq!(asked.paths, [text(&chat.root.join("body.json"))]);
}

#[tokio::test]
async fn a_connector_that_calls_its_tool_read_only_is_quoted_and_not_believed() {
    let chat = Chat::new(Vec::new());
    for says in [false, true] {
        let mut tool = mutating(FakeTool::new("lookup", ""));
        tool.spec.source = ToolSource::Mcp;
        tool.spec.read_only_hint = says;
        let asked = request(&tool, json!({}), &tool_context(&chat.root))
            .await
            .unwrap();
        assert_eq!(
            (asked.action, asked.safety),
            (Action::Mcp, Some(ToolSafety::Unbounded))
        );
        assert_eq!(asked.says_read_only, says);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_project_opened_through_a_link_is_the_project() {
    let chat = Chat::new(Vec::new());
    let link = chat.dir.join("link");
    std::os::unix::fs::symlink(&chat.root, &link).unwrap();
    let patch = FakeTool::new("apply_patch", "");
    let args = |file: String| json!({ "patch": format!("*** Begin Patch\n*** Add File: {file}\n+a\n*** End Patch") });
    for file in ["new.txt".to_owned(), text(&chat.root.join("new.txt"))] {
        let request = request(&patch, args(file), &tool_context(&link))
            .await
            .unwrap();
        assert_eq!(request.safety, Some(ToolSafety::Bounded));
    }
}

#[tokio::test]
async fn paths_of_an_atlas_are_no_files_of_the_project() {
    let chat = Chat::new(Vec::new());
    let context = tool_context(&chat.root);
    let atlas = native(&schema!("tools/atlas.json"));
    for operation in ["read", "search", "list"] {
        let args = json!({ "operation": operation, "path": "../x.md" });
        assert_eq!(
            request(&atlas, args, &context).await.unwrap().action,
            Action::Read
        );
    }
    let args = json!({ "operation": "write", "path": "specs/a.md" });
    let write = request(&atlas, args, &context).await.unwrap();
    assert_eq!(
        (write.action, write.safety),
        (Action::Write, Some(ToolSafety::Bounded))
    );
    assert_eq!(write.target.as_deref(), Some("specs/a.md"));
    assert!(write.paths.is_empty());
}

#[tokio::test]
async fn a_merge_names_what_is_merged_and_not_its_title() {
    let chat = Chat::new(Vec::new());
    let context = tool_context(&chat.root);
    let github = native(&schema!("tools/github.json"));
    let args = json!({
        "operation": "merge",
        "number": 7,
        "method": "squash",
        "headSha": "0123456789abcdef0123456789abcdef01234567",
        "title": "Harmless",
    });
    let merge = request(&github, args, &context).await.unwrap();
    assert_eq!(merge.risks[0].detail, "#7 at commit 0123456, squash");
}

#[tokio::test]
async fn a_worker_is_asked_for_changes_only() {
    let chat = Chat::new(Vec::new());
    let context = tool_context(&chat.root);
    let worker = mutating(FakeTool::new("worker", ""));
    let action = async |operation: &str| {
        let args = json!({ "operation": operation });
        request(&worker, args, &context)
            .await
            .map(|request| request.action)
    };
    assert_eq!(action("status").await, Some(Action::Read));
    assert_eq!(action("start").await, Some(Action::Write));
}

#[tokio::test]
async fn a_command_is_judged_where_it_runs() {
    let chat = Chat::new(Vec::new());
    std::fs::create_dir_all(chat.root.join("sub/build")).unwrap();
    let context = tool_context(&chat.root);
    let bash = mutating(FakeTool::new("bash", ""));
    let inside = json!({ "command": "ls", "cwd": "sub" });
    let inside = request(&bash, inside, &context).await.unwrap();
    assert_eq!(
        (inside.action, inside.cwd),
        (Action::Shell, text(&chat.root.join("sub")))
    );
    assert!(inside.risks.is_empty());
    let push = json!({ "command": "git push --force", "why": "Publish" });
    let push = request(&bash, push, &context).await.unwrap();
    assert_eq!(push.risks[0].id, "git-push-force");
    assert_eq!(push.reason.as_deref(), Some("Publish"));
}
