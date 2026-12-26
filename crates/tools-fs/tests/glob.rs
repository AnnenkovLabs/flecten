use fl_base::testing::temp_dir;
use fl_tools_fs::glob_tool;
use serde_json::json;

use crate::support::{context, put, run};

#[tokio::test]
async fn files_respect_ignores_and_entries_show_ignored_folders() {
    let dir = temp_dir();
    put(&dir, ".gitignore", "dist/\nkeep/*\n!keep/this.ts\n");
    put(&dir, "a.ts", "");
    put(&dir, "src/b.ts", "");
    put(&dir, "dist/out.ts", "");
    put(&dir, "keep/this.ts", "");
    put(&dir, "keep/that.ts", "");
    put(&dir, "node_modules/m.ts", "");
    put(&dir, ".env", "");
    let context = context(&dir);
    let files = run(
        &glob_tool(),
        json!({"pattern": "*.ts", "sort": "path"}),
        &context,
    )
    .await;
    assert_eq!(files.output, "a.ts\nkeep/this.ts\nsrc/b.ts");
    let page = run(
        &glob_tool(),
        json!({"pattern": "*.ts", "sort": "path", "maxResults": 2}),
        &context,
    )
    .await;
    assert!(
        page.output.contains("Showing 2 of 3 files. Use offset=2"),
        "{}",
        page.output
    );
    let listed = run(
        &glob_tool(),
        json!({"pattern": "*", "mode": "entries", "path": "dist"}),
        &context,
    )
    .await;
    assert_eq!(listed.output, "dist/out.ts");
    let missing = run(
        &glob_tool(),
        json!({"pattern": "*", "path": "a.ts"}),
        &context,
    )
    .await;
    assert_eq!(
        missing.error.as_deref(),
        Some("a.ts is a file; glob searches directories")
    );
}

#[tokio::test]
async fn an_overview_leaves_out_generated_folders_and_always_the_scratch() {
    let dir = temp_dir();
    for file in [
        "README.md",
        "src/main.ts",
        "vendor/huge.js",
        ".flecten-scratch/private.txt",
    ] {
        put(&dir, file, "");
    }
    let context = context(&dir);
    let entries = json!({"pattern": "*", "mode": "entries"});
    let overview = run(&glob_tool(), entries, &context).await;
    assert!(overview.output.contains("src/") && overview.output.contains("README.md"));
    assert!(!overview.output.contains("vendor"), "{}", overview.output);

    let page =
        |offset| json!({"pattern": "**/*", "sort": "path", "maxResults": 1, "offset": offset});
    for (offset, file, next) in [(0, "README.md", json!(1)), (1, "src/main.ts", json!(null))] {
        let page = run(&glob_tool(), page(offset), &context).await;
        assert_eq!(page.output.lines().next(), Some(file));
        let data = page.data.unwrap();
        assert_eq!((&data["total"], &data["nextOffset"]), (&json!(2), &next));
    }
    let all = json!({"pattern": "**/*", "hidden": true, "includeGenerated": true});
    let all = run(&glob_tool(), all, &context).await.output;
    assert!(
        all.contains("vendor/huge.js") && !all.contains("private.txt"),
        "{all}"
    );
}
