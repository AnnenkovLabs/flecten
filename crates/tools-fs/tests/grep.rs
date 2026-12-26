use fl_base::testing::temp_dir;
use fl_tools_fs::grep_tool;
use serde_json::{Value, json};

use crate::support::{context, put, run};

async fn grep(root: &std::path::Path, args: Value) -> String {
    let result = run(&grep_tool(), args, &context(root)).await;
    assert!(result.ok, "{:?}", result.error);
    result.output
}

#[tokio::test]
async fn flags_shape_the_output() {
    let dir = temp_dir();
    put(&dir, "a.ts", "Needle\nneedle\nother\n");
    put(&dir, "b.md", "other\n");
    let any = grep(&dir, json!({"pattern": "needle", "caseSensitive": false})).await;
    assert!(any.contains("a.ts:1") && any.contains("a.ts:2"), "{any}");
    let around = grep(&dir, json!({"pattern": "needle", "context": 1})).await;
    assert!(
        around.contains("a.ts-1- Needle\na.ts:2: needle\na.ts-3- other"),
        "{around}"
    );
    let after = grep(&dir, json!({"pattern": "Needle", "afterContext": 2})).await;
    assert_eq!(after, "a.ts:1: Needle\na.ts-2- needle\na.ts-3- other");
    assert_eq!(
        grep(
            &dir,
            json!({"pattern": "needle", "caseSensitive": false, "count": true})
        )
        .await,
        "a.ts:2"
    );
    assert_eq!(
        grep(&dir, json!({"pattern": "other", "filesWithMatches": true})).await,
        "a.ts\nb.md"
    );
    assert_eq!(
        grep(
            &dir,
            json!({"pattern": "other", "filesWithMatches": true, "type": "ts"})
        )
        .await,
        "a.ts"
    );
    assert_eq!(
        grep(
            &dir,
            json!({"pattern": "needle\nother", "multiline": true, "count": true})
        )
        .await,
        "a.ts:2"
    );
    assert_eq!(
        grep(&dir, json!({"pattern": "nothing_here"})).await,
        "No matches found"
    );
}

#[tokio::test]
async fn look_around_runs_on_the_backtracking_engine() {
    let dir = temp_dir();
    put(&dir, "a.txt", "foobar\nfoobaz\n");
    assert_eq!(
        grep(&dir, json!({"pattern": "foo(?=baz)"})).await,
        "a.txt:2: foobaz"
    );
}

#[tokio::test]
async fn secrets_hidden_and_ignored_files_stay_out() {
    let dir = temp_dir();
    put(&dir, ".gitignore", "ignored.ts\nskip/\n");
    put(&dir, "a.ts", "needle_value\n");
    put(&dir, "ignored.ts", "needle_value\n");
    put(&dir, "skip/c.ts", "needle_value\n");
    put(&dir, ".env", "needle_value\n");
    put(&dir, "secrets.json", "needle_value\n");
    put(&dir, ".flecten-migration/v1/x.json", "needle_value\n");
    put(&dir, ".hidden.ts", "needle_value\n");
    let plain = grep(
        &dir,
        json!({"pattern": "needle_value", "filesWithMatches": true}),
    )
    .await;
    assert_eq!(plain, "a.ts");
    let hidden = grep(
        &dir,
        json!({"pattern": "needle_value", "filesWithMatches": true, "hidden": true}),
    )
    .await;
    assert_eq!(hidden, ".hidden.ts\na.ts");
    // The related-word search keeps the same files out.
    let related = grep(&dir, json!({"pattern": "value needle", "hidden": true})).await;
    assert!(related.contains("BM25"), "{related}");
    assert!(
        !related.contains("secrets") && !related.contains(".env"),
        "{related}"
    );
}

#[tokio::test]
async fn literal_text_and_names_with_colons_are_not_patterns() {
    let dir = temp_dir();
    put(&dir, "source.ts", "value = [Needle](x)\nvalue = Needle\n");
    let args = json!({"pattern": "[needle](x)", "literal": true, "caseSensitive": false});
    let found = grep(&dir, args).await;
    assert!(
        found.contains("source.ts:1:") && !found.contains("source.ts:2:"),
        "{found}"
    );

    std::fs::remove_file(dir.join("source.ts")).unwrap();
    let name = if cfg!(windows) {
        "part-12-source.ts"
    } else {
        "part:12:source.ts"
    };
    put(&dir, name, "before\nneedle\nafter\nneedle\n");
    let args = json!({"pattern": "needle", "context": 1, "maxResults": 1});
    let result = run(&grep_tool(), args, &context(&dir)).await;
    let shown = &result.output;
    assert!(shown.contains(&format!("{name}-1- before")), "{shown}");
    assert!(shown.contains(&format!("{name}:2: needle")), "{shown}");
    assert!(shown.contains("limit reached"), "{shown}");
    assert_eq!(result.data.unwrap()["count"], 1);
}

#[tokio::test]
async fn limits_pages_and_definitions() {
    let dir = temp_dir();
    put(&dir, "a.ts", "needle\n");
    put(&dir, "b.ts", "needle\n");
    let limited = grep(&dir, json!({"pattern": "needle", "maxResults": 1})).await;
    assert!(limited.starts_with("a.ts:1: needle") && limited.contains("limit reached"));
    let next = grep(&dir, json!({"pattern": "needle", "offset": 1})).await;
    assert_eq!(next, "b.ts:1: needle");

    put(
        &dir,
        "src/sum.ts",
        "export function addUp(a: number) {\n  return a + 1;\n}\n",
    );
    let context = context(&dir);
    let first = run(&grep_tool(), json!({"pattern": "addUp"}), &context).await;
    assert!(
        first.output.contains("src/sum.ts-2-   return a + 1;"),
        "{}",
        first.output
    );
    let again = run(&grep_tool(), json!({"pattern": "addUp"}), &context).await;
    assert!(!again.output.contains("return a + 1"), "{}", again.output);
    let related = grep(&dir, json!({"pattern": "up add function"})).await;
    assert!(related.contains("src/sum.ts:1:"), "{related}");
    let exact = grep(&dir, json!({"pattern": "up add function", "literal": true})).await;
    assert_eq!(exact, "No matches found");
}

#[test]
fn matches_name_the_place_they_come_from() {
    let from = |args: Value| json!(grep_tool().provenance(&args));
    let named = from(json!({ "pattern": "x", "path": "src" }));
    assert_eq!(named, json!({ "source": "file", "ref": "src" }));
    assert_eq!(from(json!({ "pattern": "x" }))["ref"], ".");
}
