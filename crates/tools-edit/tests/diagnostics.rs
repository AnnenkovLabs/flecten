//! What a change broke is told in the result of the tool that made it.

use std::sync::Arc;

use fl_base::testing::temp_dir;
use fl_diagnostics::DiagnosticsService;
use serde_json::json;

use crate::support::{Quiet, context, edit, patch, run, seen};

#[tokio::test]
async fn a_result_names_new_errors_and_not_the_ones_that_moved() {
    let dir = temp_dir();
    let mut context = context(&dir);
    context.diagnostics = Some(Arc::new(DiagnosticsService::new(&dir, Arc::new(|| false))));
    seen(
        &context,
        "broken.ts",
        "export const ok = 1;\nexport const two = 2;\n",
    );
    let change =
        |old: &str, new: &str| json!({ "path": "broken.ts", "oldString": old, "newString": new });
    let broke = edit(
        &context,
        change("export const two = 2;", "export const two = ;"),
    )
    .await;
    assert!(
        broke.ok && broke.output.contains("New diagnostics in broken.ts"),
        "{broke:?}"
    );
    let moved = edit(
        &context,
        change("export const ok = 1;", "// note\nexport const ok = 1;"),
    )
    .await;
    assert!(
        moved.ok && !moved.output.contains("New diagnostics"),
        "{moved:?}"
    );

    let write = json!({ "path": "config.json", "content": "{ \"broken\": " });
    let written = run(fl_tools_fs::write_tool(Arc::new(Quiet)), write, &context).await;
    assert!(
        written.output.contains("New diagnostics in config.json"),
        "{written:?}"
    );

    seen(&context, "b.json", "{\n  \"a\": 1\n}\n");
    let patched = patch(
        &context,
        "*** Update File: b.json\n@@\n {\n-  \"a\": 1\n+  \"a\":\n }",
    )
    .await;
    assert!(
        patched.ok && patched.output.contains("New diagnostics in b.json"),
        "{patched:?}"
    );
}
