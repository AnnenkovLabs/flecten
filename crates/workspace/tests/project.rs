//! The explorer, the search, the index and the Git panel at their edges.

use std::path::PathBuf;

use fl_base::testing::{TempDir, temp_dir};
use fl_workspace::{
    change_workspace_file, list_workspace_files, replace_workspace, search_workspace, workspace_git,
};
use serde_json::{Value, json};

use crate::files::{git, write};

/// A project without Git. The broken `.git` above it keeps git out of the repository of the tests.
fn plain() -> (TempDir, PathBuf) {
    let root = temp_dir();
    std::fs::write(root.join(".git"), "no repository").unwrap();
    let folder = root.join("project");
    std::fs::create_dir(&folder).unwrap();
    (root, folder)
}

#[tokio::test]
async fn the_explorer_shows_empty_folders_and_never_leaves_the_project() {
    let (_root, folder) = plain();
    let change = |input: Value| change_workspace_file(folder.to_path_buf(), input);
    for path in ["src", "empty"] {
        change(json!({ "operation": "create", "path": path, "directory": true }))
            .await
            .unwrap();
    }
    change(json!({ "operation": "create", "path": "src/a.ts", "directory": false }))
        .await
        .unwrap();
    write(&folder, "src/a.ts", "const answer = 42;\n");
    let index = list_workspace_files(folder.to_path_buf()).await.unwrap();
    assert_eq!(
        (index.files, index.directories),
        (vec!["src/a.ts".into()], vec!["empty".into(), "src".into()])
    );
    change(json!({ "operation": "rename", "path": "src/a.ts", "destination": "empty/b.ts" }))
        .await
        .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(std::env::temp_dir(), folder.join("outside")).unwrap();
    for refused in [
        json!({ "operation": "create", "path": "empty/b.ts", "directory": false }),
        json!({ "operation": "rename", "path": "src", "destination": "empty" }),
        json!({ "operation": "trash", "path": "empty" }),
        json!({ "operation": "create", "path": ".flecten/no", "directory": false }),
        json!({ "operation": "create", "path": "outside/escaped", "directory": false }),
        json!({ "operation": "rename", "path": "outside", "destination": "link" }),
    ] {
        assert!(change(refused.clone()).await.is_err(), "{refused}");
    }
    change(json!({ "operation": "trash", "path": "empty", "confirm": true }))
        .await
        .unwrap();
    let trash = std::fs::read_dir(folder.join(".flecten/ide-trash"))
        .unwrap()
        .map(Result::unwrap)
        .find(|entry| entry.file_name() != ".gitignore")
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(trash.path().join("b.ts")).unwrap(),
        "const answer = 42;\n"
    );
}

#[tokio::test]
async fn a_search_knows_words_and_case_and_leaves_out_what_nobody_wrote() {
    let (_root, folder) = plain();
    let find = async |query: &str, options: Value| {
        let mut input = json!({ "query": query });
        input
            .as_object_mut()
            .unwrap()
            .extend(options.as_object().unwrap().clone());
        search_workspace(folder.to_path_buf(), input).await.unwrap()
    };
    let text = "const answer = 'a.b';\nAnswer answers answer\nключ ключи\nsecret ghp_abcdefghijklmnopqrstuvwxyz0123456789\n";
    write(&folder, "sample.ts", text);
    write(&folder, "unicode.txt", "İ needle\n");
    for (query, options, count) in [
        ("answer", json!({ "wholeWord": true }), 3),
        (
            "answer",
            json!({ "wholeWord": true, "caseSensitive": true }),
            2,
        ),
        ("ключ", json!({ "wholeWord": true }), 1),
        ("ghp_abcdefghijklmnopqrstuvwxyz", json!({}), 0),
        ("answer", json!({ "include": "missing/" }), 0),
    ] {
        assert_eq!(find(query, options).await.matches.len(), count, "{query}");
    }
    for (query, column) in [("a.b", 17), ("needle", 3)] {
        let found = find(query, json!({})).await.matches;
        assert_eq!(
            (found.len(), found[0].line, found[0].column),
            (1, 1, column),
            "{query}"
        );
    }
    write(&folder, "many.txt", "needle\n".repeat(600));
    let many = find("needle", json!({})).await;
    assert_eq!((many.matches.len(), many.limited), (500, true));

    for path in [
        "node_modules/pkg/index.js",
        ".next/chunk.js",
        "bun.lock",
        "bundle.min.js",
        "real.ts",
    ] {
        write(&folder, path, "uniqueToken\n");
    }
    for path in ["image.png", "raw-bin"] {
        write(&folder, path, "uniqueToken\0\u{1}");
    }
    let found = find("uniqueToken", json!({})).await.matches;
    assert_eq!(
        found
            .iter()
            .map(|found| found.path.as_str())
            .collect::<Vec<_>>(),
        ["real.ts"]
    );
}

#[tokio::test]
async fn a_replacement_leaves_alone_what_changed_after_the_preview() {
    let (_root, folder) = plain();
    write(&folder, "a.txt", "hello hello\n");
    write(&folder, "b.txt", "Hello\n");
    write(&folder, "unicode.txt", "İ hello\n");
    let mut command =
        json!({ "action": "preview", "query": "hello", "replacement": "world", "wholeWord": true });
    let planned = replace_workspace(folder.to_path_buf(), command.clone())
        .await
        .unwrap();
    let counts: Vec<_> = planned["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["count"].clone())
        .collect();
    assert_eq!(counts, [2, 1, 1]);
    write(&folder, "b.txt", "external edit\n");
    command["action"] = "apply".into();
    command["files"] = planned["files"].clone();
    let applied = replace_workspace(folder.to_path_buf(), command)
        .await
        .unwrap();
    assert_eq!(
        (&applied["completed"], &applied["errors"][0]["path"]),
        (&json!(["a.txt", "unicode.txt"]), &json!("b.txt"))
    );
    let texts = ["a.txt", "b.txt", "unicode.txt"]
        .map(|path| std::fs::read_to_string(folder.join(path)).unwrap());
    assert_eq!(texts, ["world world\n", "external edit\n", "İ world\n"]);
}

#[tokio::test]
async fn the_index_has_limits_and_says_so() {
    let (_root, folder) = plain();
    let deep = vec!["nested"; 40].join("/") + "/deep.txt";
    write(&folder, &deep, "x");
    let index = list_workspace_files(folder.to_path_buf()).await.unwrap();
    assert!(!index.files.contains(&deep));
    for number in 0..2010 {
        std::fs::create_dir(folder.join(format!("folder-{number}"))).unwrap();
    }
    let index = list_workspace_files(folder.to_path_buf()).await.unwrap();
    assert!(index.limited && index.directories.len() <= 2000);

    let (_root, folder) = plain();
    for number in 0..5010 {
        write(&folder, &format!("{number}.txt"), "");
    }
    let found = search_workspace(folder.to_path_buf(), json!({ "query": "missing" }))
        .await
        .unwrap();
    assert!(found.limited && found.matches.is_empty());
    git(&folder, &["init", "-q"]);
    let index = list_workspace_files(folder.to_path_buf()).await.unwrap();
    assert!(index.limited && index.files.len() <= 5000);
}

#[tokio::test]
async fn a_repository_hides_what_it_ignores_and_what_a_migration_kept() {
    let folder = temp_dir();
    git(&folder, &["init", "-q"]);
    write(&folder, ".gitignore", "*.log\n");
    for path in [
        "src/main.ts",
        "a.log",
        ".flecten-migration/v1/originals/secrets.json",
    ] {
        write(&folder, path, "private");
    }
    let index = list_workspace_files(folder.to_path_buf()).await.unwrap();
    assert_eq!(index.files, [".gitignore", "src/main.ts"]);
}

#[tokio::test]
async fn the_git_panel_takes_a_path_by_its_letters_and_undoes_a_stage() {
    let folder = temp_dir();
    git(&folder, &["init", "-q"]);
    for (key, value) in [
        ("user.name", "T"),
        ("user.email", "t@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        git(&folder, &["config", key, value]);
    }
    write(&folder, "a.txt", "first\n");
    git(&folder, &["add", "a.txt"]);
    git(&folder, &["commit", "-q", "-m", "initial"]);
    write(&folder, "a.txt", "second\n");
    let act = async |input: Value| workspace_git(folder.to_path_buf(), input).await;
    let status = act(json!({ "action": "status" })).await.unwrap();
    assert_eq!(
        status["entries"],
        json!([{ "path": "a.txt", "index": " ", "worktree": "M" }])
    );
    let diff = act(json!({ "action": "diff", "path": "a.txt", "staged": false }))
        .await
        .unwrap();
    assert!(diff["text"].as_str().unwrap().contains("+second"), "{diff}");
    assert!(
        act(json!({ "action": "stage", "path": "." }))
            .await
            .is_err()
    );
    write(&folder, "a[1].txt", "literal\n");
    write(&folder, "a1.txt", "other\n");
    act(json!({ "action": "stage", "path": "a.txt" }))
        .await
        .unwrap();
    act(json!({ "action": "stage", "path": "a[1].txt" }))
        .await
        .unwrap();
    act(json!({ "action": "unstage", "path": "a.txt" }))
        .await
        .unwrap();
    let status = act(json!({ "action": "status" })).await.unwrap();
    let mut entries = status["entries"].as_array().unwrap().clone();
    entries.sort_by_key(|entry| entry["path"].as_str().unwrap().to_owned());
    let expected = json!([
        { "path": "a.txt", "index": " ", "worktree": "M" },
        { "path": "a1.txt", "index": "?", "worktree": "?" },
        { "path": "a[1].txt", "index": "A", "worktree": " " },
    ]);
    assert_eq!(json!(entries), expected);
    act(json!({ "action": "unstage", "path": "a[1].txt" }))
        .await
        .unwrap();
    assert!(
        act(json!({ "action": "commit", "message": "nothing" }))
            .await
            .is_err()
    );
}
