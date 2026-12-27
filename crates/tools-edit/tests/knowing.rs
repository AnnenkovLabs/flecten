//! Which changes a file takes that the model did not read, or that changed since.

use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_policy::{WorkspacePolicy, WorkspacePolicyOptions};
use fl_ports::{ReadState, ToolContext};
use serde_json::{Value, json};

use crate::support::{context, edit, patch, seen, text};

fn put(context: &ToolContext, name: &str, content: &str) {
    std::fs::write(context.cwd.join(name), content).expect("a file");
}

fn state(context: &ToolContext, name: &str) -> ReadState {
    let path = context.cwd.join(name);
    let now = text(context, name);
    context.reads.verify(&path.to_string_lossy(), &now)
}

fn replace(name: &str, old: &str, new: &str) -> Value {
    json!({ "path": name, "oldString": old, "newString": new })
}

#[tokio::test]
async fn text_seen_through_another_tool_is_enough_for_an_edit() {
    let dir = temp_dir();
    let context = context(&dir);
    // `sed -n` in bash showed these lines, so the read tracker knows nothing of them.
    put(&context, "data.js", "docs: \"Docs\",\ndl: \"Get\",\nend\n");
    let done = edit(
        &context,
        replace("data.js", "dl: \"Get\",", "dl: \"Load\","),
    )
    .await;
    assert!(done.ok, "{:?}", done.error);
    let done = patch(&context, "*** Update File: data.js\n@@\n-end\n+END").await;
    assert!(done.ok, "{:?}", done.error);
    assert_eq!(
        text(&context, "data.js"),
        "docs: \"Docs\",\ndl: \"Load\",\nEND\n"
    );
    // The rest of the file is still unknown, so nothing may replace it whole.
    assert_eq!(state(&context, "data.js"), ReadState::Unread);
    let deleted = patch(&context, "*** Delete File: data.js").await;
    assert!(
        deleted
            .error
            .expect("an error")
            .starts_with("Read data.js before")
    );
    let moved = "*** Update File: data.js\n*** Move to: moved.js";
    assert!(patch(&context, moved).await.ok);
    assert_eq!(state(&context, "moved.js"), ReadState::Unread);
}

#[tokio::test]
async fn an_edit_outlives_a_change_elsewhere_in_the_file() {
    let dir = temp_dir();
    let context = context(&dir);
    seen(
        &context,
        "a.ts",
        "import a from './a';\nfn();\n  if (x) {\n    y();\n  }\n",
    );
    // A script rewrote the imports and a formatter the indentation.
    let formatted = "import a from './a.ts';\nfn();\n\tif (x) {\n\t\ty();\n\t}\n";
    put(&context, "a.ts", formatted);
    let done = edit(&context, replace("a.ts", "fn();", "gn();")).await;
    assert!(done.ok, "{:?}", done.error);
    let done = edit(&context, replace("a.ts", "y();", "z();")).await;
    assert!(done.ok, "{:?}", done.error);
    assert_eq!(state(&context, "a.ts"), ReadState::Changed);

    let stale = edit(&context, replace("a.ts", "import a from './a';", "")).await;
    let error = stale.error.expect("an error");
    assert!(
        error.starts_with("a.ts changed after it was read."),
        "{error}"
    );
}

#[tokio::test]
async fn a_place_that_is_only_guessed_needs_a_read() {
    let dir = temp_dir();
    let context = context(&dir);
    let body = "start {\n  one = 1;\n  two = 2;\n}\nx\nx\n";
    put(&context, "a", body);
    let rough = replace("a", "start {\n  one = 1;\n  two = 3;\n}", "gone");
    let refused = edit(&context, rough.clone()).await.error.expect("an error");
    assert!(
        refused.starts_with("a was not read in this session."),
        "{refused}"
    );
    let twice = patch(&context, "*** Update File: a\n@@\n-x\n+y").await;
    let refused = twice.error.expect("an error");
    assert!(refused.contains("fits more than one place"), "{refused}");
    assert_eq!(text(&context, "a"), body);

    seen(&context, "a", body);
    assert!(edit(&context, rough).await.ok);
    assert!(patch(&context, "*** Update File: a\n@@\n-x\n+y").await.ok);
}

#[tokio::test]
async fn an_error_never_quotes_a_file_that_may_not_be_read() {
    let dir = temp_dir();
    let mut context = context(&dir);
    std::fs::create_dir(dir.join("private")).expect("a folder");
    let options = WorkspacePolicyOptions {
        workspace_root: context.cwd.to_path_buf(),
        read_deny_prefixes: vec!["private".into()],
        ..WorkspacePolicyOptions::default()
    };
    context.boundary.sandbox = Some(Arc::new(WorkspacePolicy::new(options)));
    put(&context, "private/a", "name = me\ntoken = hidden\n");
    for old in ["name = me\ntoken = guess", "name = me"] {
        let refused = edit(&context, replace("private/a", old, "x")).await;
        let error = refused.error.expect("an error");
        assert_eq!(error, "Read private/a before changing it.");
    }
}
