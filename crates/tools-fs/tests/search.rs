//! What the model finds with `grep` and `glob`, and in which order.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use fl_base::testing::temp_dir;
use fl_events::ToolResult;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};
use fl_policy::{RuleEngine, RuleEngineOptions, WorkspacePolicy, WorkspacePolicyOptions};
use fl_ports::ReadState;
use fl_tools_fs::{glob_tool, grep_tool};
use serde_json::{Value, json};

use crate::support::{context, put, run};

const BM25: &str = "[No exact regex matches; showing BM25 identifier matches]";

async fn grep(root: &Path, args: Value) -> ToolResult {
    let result = run(&grep_tool(), args, &context(root)).await;
    assert!(result.ok, "{:?}", result.error);
    result
}

async fn glob(root: &Path, args: Value) -> ToolResult {
    let result = run(&glob_tool(), args, &context(root)).await;
    assert!(result.ok, "{:?}", result.error);
    result
}

/// The files both searches find below `path`.
async fn found(root: &Path, path: Option<&str>) -> [String; 2] {
    let mut files = json!({ "pattern": "*.ts", "sort": "path" });
    let mut lines = json!({ "pattern": "needle", "filesWithMatches": true });
    if let Some(path) = path {
        files["path"] = path.into();
        lines["path"] = path.into();
    }
    [
        glob(root, files).await.output,
        grep(root, lines).await.output,
    ]
}

#[tokio::test]
async fn ignore_files_count_from_their_folder_and_cannot_reopen_a_closed_one() {
    let dir = temp_dir();
    put(&dir, ".gitignore", "*.ts\n!other/*.ts\n");
    let nested = "!keep.ts\n/anchored.ts\nskip/\n!skip/revive.ts\n";
    put(&dir, "pkg/.gitignore", nested);
    for path in [
        "root.ts",
        "pkg/hidden.ts",
        "pkg/keep.ts",
        "pkg/anchored.ts",
        "pkg/skip/revive.ts",
        "other/keep.ts",
    ] {
        put(&dir, path, "needle\n");
    }
    assert_eq!(found(&dir, None).await, ["other/keep.ts\npkg/keep.ts"; 2]);
    assert_eq!(found(&dir, Some("pkg")).await, ["pkg/keep.ts"; 2]);

    let nested = temp_dir();
    put(&nested, "pkg/.gitignore", "/src/ignored.ts\n");
    for path in [
        "pkg/src/keep.ts",
        "pkg/src/ignored.ts",
        "pkg/dist/output.ts",
    ] {
        put(&nested, path, "needle\n");
    }
    assert_eq!(found(&nested, Some("pkg")).await, ["pkg/src/keep.ts"; 2]);
}

#[tokio::test]
async fn the_newest_files_come_first_and_equal_ones_by_name() {
    let dir = temp_dir();
    let stamp = |name: &str, seconds: u64| {
        put(&dir, name, "");
        let file = std::fs::File::options()
            .write(true)
            .open(dir.join(name))
            .expect("a file");
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        file.set_modified(time).expect("a time");
    };
    for name in ["c.ts", "a.ts", "b.ts"] {
        stamp(name, 1_700_000_000);
    }
    let page = glob(&dir, json!({ "pattern": "*.ts", "maxResults": 2 })).await;
    assert!(page.output.starts_with("a.ts\nb.ts\n"), "{}", page.output);
    let data = page.data.expect("data");
    let counts = (&data["count"], &data["total"], &data["nextOffset"]);
    assert_eq!(counts, (&json!(2), &json!(3), &json!(2)));
    stamp("z.ts", 1_800_000_000);
    let files = glob(&dir, json!({ "pattern": "*.ts" })).await.output;
    assert_eq!(files, "z.ts\na.ts\nb.ts\nc.ts");
}

#[tokio::test]
async fn a_match_in_a_line_of_a_megabyte_is_found_and_not_printed_whole() {
    let dir = temp_dir();
    let line = format!(
        "{}TARGET_TOKEN{}\n",
        "x".repeat(1_200_000),
        "y".repeat(100_000)
    );
    put(&dir, "page.js", &line);
    let found = grep(&dir, json!({ "pattern": "TARGET_TOKEN", "literal": true }))
        .await
        .output;
    assert!(
        found.contains("page.js:1") && found.len() < 10_000,
        "{}",
        found.len()
    );
}

#[tokio::test]
async fn generated_files_and_pipes_are_passed_over_unless_they_are_named() {
    let dir = temp_dir();
    put(&dir, "src.ts", "const needleToken = 42;\n");
    put(&dir, "package-lock.json", "{\"name\": \"needleToken\"}\n");
    put(&dir, "bun.lock", "needleToken\n");
    put(&dir, "bundle.min.js", "var needleToken=42;\n");
    if cfg!(unix) {
        let made = std::process::Command::new("mkfifo")
            .arg(dir.join("pipe"))
            .status();
        assert!(made.is_ok_and(|status| status.success()));
    }
    let broad = json!({ "pattern": "needleToken", "filesWithMatches": true });
    assert_eq!(grep(&dir, broad).await.output, "src.ts");
    let named = json!({ "pattern": "needleToken", "glob": "package-lock.json" });
    assert!(
        grep(&dir, named)
            .await
            .output
            .contains("package-lock.json:1:")
    );
    let hidden = json!({ "pattern": "**/*", "hidden": true });
    put(&dir, ".flecten-migration/v1/originals/a.txt", "x");
    assert!(
        !glob(&dir, hidden)
            .await
            .output
            .contains(".flecten-migration")
    );
}

#[tokio::test]
async fn words_find_an_identifier_past_many_unrelated_files() {
    let dir = temp_dir();
    for index in 0..260 {
        let text = "How to configure unrelated auth settings.\n";
        put(&dir, &format!("docs/doc-{index:03}.md"), text);
    }
    put(
        &dir,
        "src/session-token.ts",
        "export function verifySessionAuthToken(raw: string): boolean {\n  return raw.startsWith('Bearer ');\n}",
    );
    put(
        &dir,
        "src/process.ts",
        "export function killTerminalProcessTree(pid: number): void {\n  process.kill(pid);\n}",
    );
    for (pattern, line) in [
        (
            "how to verify session token",
            "src/session-token.ts:1: export function verifySessionAuthToken",
        ),
        // One of the words is nowhere.
        (
            "terminal abort process tree",
            "src/process.ts:1: export function killTerminalProcessTree",
        ),
    ] {
        let output = grep(&dir, json!({ "pattern": pattern })).await.output;
        assert!(output.contains(line) && output.contains(BM25), "{output}");
    }
    let literal = json!({ "pattern": "terminal process tree", "literal": true });
    let none = grep(&dir, literal).await;
    assert_eq!(none.output, "No matches found");
    let data = none.data.expect("data");
    assert_eq!(
        (&data["kind"], &data["count"]),
        (&json!("search"), &json!(0))
    );
}

#[tokio::test]
async fn a_match_over_several_lines_shows_each_of_them() {
    let dir = temp_dir();
    let text = "export async function startWorker(\n  brief: string,\n  timeoutMs: number,\n): Promise<void> {\n  return undefined;\n}";
    put(&dir, "sig.ts", text);
    let regex = json!({ "pattern": "startWorker\\(.*timeoutMs: number", "multiline": true });
    let output = grep(&dir, regex).await.output;
    for line in [
        "sig.ts:1: export async function startWorker(",
        "sig.ts:2:   brief: string,",
        "sig.ts:3:   timeoutMs: number,",
    ] {
        assert!(output.contains(line), "{output}");
    }
    let pattern = "brief: string,\n  timeoutMs: number,";
    let literal = json!({ "pattern": pattern, "literal": true, "multiline": true });
    let output = grep(&dir, literal).await.output;
    assert!(
        output.contains("sig.ts:2:   brief: string,")
            && output.contains("sig.ts:3:   timeoutMs: number,"),
        "{output}"
    );
}

#[tokio::test]
async fn definitions_come_first_with_their_body_and_count_as_read() {
    let dir = temp_dir();
    let source = "export async function verifyToken(token: string): Promise<boolean> {\n  return Boolean(token);\n}\n";
    put(&dir, "src/auth.ts", source);
    put(
        &dir,
        "tests/auth.test.ts",
        "const x = verifyToken(token);\n",
    );
    let output = grep(&dir, json!({ "pattern": "verifyToken" })).await.output;
    assert!(
        output.starts_with("src/auth.ts:1: export async function verifyToken(token: string): Promise<boolean> {\nsrc/auth.ts-2-   return Boolean(token);"),
        "{output}"
    );
    assert!(output.contains("tests/auth.test.ts:1:"), "{output}");

    // The same in a folder outside the project, and the file can be edited at once.
    let elsewhere = temp_dir();
    let context = context(&elsewhere);
    let args = json!({ "pattern": "verifyToken", "path": dir.to_string_lossy() });
    let outside = run(&grep_tool(), args, &context).await;
    assert!(
        outside.output.contains("return Boolean(token);"),
        "{}",
        outside.output
    );
    let file = dir.join("src/auth.ts");
    let state = context.reads.verify(&file.to_string_lossy(), source);
    assert_eq!(state, ReadState::Current);
}

#[tokio::test]
async fn context_names_the_function_around_a_match_and_pages_count_matches() {
    let dir = temp_dir();
    let source = "export async function handleReconnect(id: string): Promise<void> {\n  const a = 1;\n  const b = 2;\n  const c = 3;\n  const targetMarker = id.trim();\n  return void (a + b + c + targetMarker.length);\n}";
    put(&dir, "src/service.ts", source);
    let output = grep(&dir, json!({ "pattern": "targetMarker", "context": 1 }))
        .await
        .output;
    assert!(
        output.contains(
            "src/service.ts-1- export async function handleReconnect(id: string): Promise<void> {"
        ) && output.contains("src/service.ts:5:   const targetMarker = id.trim();"),
        "{output}"
    );
    put(&dir, "a.txt", "line1\nmatchA\nline3\nmatchB\nline5\n");
    let second = json!({
        "pattern": "match", "path": "a.txt", "beforeContext": 1, "afterContext": 0,
        "offset": 1, "maxResults": 1,
    });
    assert_eq!(
        grep(&dir, second).await.output,
        "a.txt-3- line3\na.txt:4: matchB"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_search_from_above_shows_nothing_that_is_denied_below() {
    let dir = temp_dir();
    put(&dir, "public.txt", "needle public");
    put(&dir, "private/secret.txt", "needle denied");
    put(&dir, ".env", "needle token");
    std::os::unix::fs::symlink(dir.join("private/secret.txt"), dir.join("alias.txt"))
        .expect("a link");
    let mut context = context(&dir);
    context.boundary.sandbox = Some(Arc::new(WorkspacePolicy::new(WorkspacePolicyOptions {
        workspace_root: dir.to_path_buf(),
        ..WorkspacePolicyOptions::default()
    })));
    let mut deny = PermissionRule::new(PermissionAction::Read, PermissionPolicy::Deny);
    deny.path_prefix = Some("private".into());
    let rules = vec![
        PermissionRule::new(PermissionAction::Read, PermissionPolicy::Auto),
        deny,
    ];
    let options = RuleEngineOptions {
        rules,
        ..RuleEngineOptions::default()
    };
    context.permissions = Some(Arc::new(RuleEngine::new(options, None, None)));
    let args = json!({ "pattern": "needle", "literal": true, "hidden": true });
    let lines = run(&grep_tool(), args, &context).await;
    assert_eq!(lines.output, "public.txt:1: needle public");
    let files = run(
        &glob_tool(),
        json!({ "pattern": "*", "hidden": true }),
        &context,
    )
    .await;
    assert_eq!(files.output, "public.txt");
}

#[tokio::test]
async fn grep_ends_lines_as_windows_does_and_names_what_it_leaves_out() {
    let dir = temp_dir();
    put(&dir, "a.txt", "alpha\r\nbeta\r\n");
    let found = grep(&dir, json!({ "pattern": "alpha$" })).await.output;
    assert!(found.contains("a.txt") && !found.contains(BM25), "{found}");
    put(&dir, "big.txt", &"alpha\n".repeat(200_000));
    let found = grep(&dir, json!({ "pattern": "al(?=pha)" })).await.output;
    assert!(
        found.contains("big.txt") && found.contains("over 1 MB"),
        "{found}"
    );
}

#[tokio::test]
async fn rules_above_a_folder_without_a_repository_hide_nothing_in_it() {
    // Not `temp_dir`: that one is inside the repository of these sources.
    let dir = std::env::temp_dir().join(format!("flecten-walk-{}", std::process::id()));
    put(&dir, ".gitignore", "*.ts\n");
    put(&dir, "plain/kept.ts", "needle\n");
    let found = glob(&dir.join("plain"), json!({ "pattern": "*.ts" })).await;
    std::fs::remove_dir_all(&dir).expect("a folder of the test");
    assert!(found.output.contains("kept.ts"), "{}", found.output);
}
