use std::path::Path;
use std::process::Command;

use fl_base::testing::temp_dir;
use fl_workspace::{
    PREVIEW_BYTES, change_workspace_file, keep_draft, list_drafts, list_workspace_files,
    preview_file, replace_workspace, save_project_file, search_workspace, workspace_git,
};
use serde_json::json;

pub fn write(root: &Path, path: &str, data: impl AsRef<[u8]>) {
    let target = root.join(path);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(target, data).unwrap();
}

pub fn git(cwd: &Path, args: &[&str]) {
    let done = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}");
}

#[tokio::test]
async fn preview_bounds_redacts_and_stays_inside() {
    let folder = temp_dir();
    let outside = temp_dir();
    let read = |path: &str| preview_file(folder.to_path_buf(), path.to_owned());
    write(
        &folder,
        "a.ts",
        "\u{feff}export const token = 'ghp_abcdefghijklmnopqrstuvwxyz0123456789';\n",
    );
    let source = read("a.ts").await.unwrap();
    assert!(!source.text.contains("ghp_abc"));
    assert!(source.text.starts_with("export"));
    assert_eq!(source.hash, None);

    write(&outside, "secret.txt", "nope\n");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outside.join("secret.txt"), folder.join("link.txt")).unwrap();
        let error = read("link.txt").await.unwrap_err();
        assert!(error.message.contains("outside"));
    }
    assert!(
        read("missing")
            .await
            .unwrap_err()
            .message
            .contains("not found")
    );
    write(&folder, ".flecten/secrets.json", "{}");
    let error = read(".flecten/secrets.json").await.unwrap_err();
    assert!(error.message.contains("protected"));

    let line = format!("{}\n", "x".repeat(99));
    write(&folder, "big.log", line.repeat(PREVIEW_BYTES / 50));
    let big = read("big.log").await.unwrap();
    assert!(big.truncated && big.text.ends_with('\n') && big.text.len() <= PREVIEW_BYTES);

    write(&folder, "i.png", [0x89, 0x50, 0x4e, 0x47, 0, 0]);
    let image = serde_json::to_value(read("i.png").await.unwrap()).unwrap();
    assert_eq!(image["kind"], "image");
    assert_eq!(image["mime"], "image/png");
    assert_eq!(image["readOnlyReason"], "Binary file (read-only).");
}

#[tokio::test]
async fn saves_only_the_version_that_was_opened() {
    let folder = temp_dir();
    let root = folder.to_path_buf();
    write(&folder, "a.txt", "\u{feff}one\n");
    let open = preview_file(root.clone(), "a.txt".into()).await.unwrap();
    let request = json!({ "path": "a.txt", "text": "two\n", "expectedHash": open.hash, "type": "files.write" });
    let saved = save_project_file(root.clone(), request.clone())
        .await
        .unwrap();
    assert_eq!(saved.text, "two\n");
    assert!(
        std::fs::read(folder.join("a.txt"))
            .unwrap()
            .starts_with(&[0xef, 0xbb, 0xbf])
    );
    let stale = save_project_file(root, request).await.unwrap_err();
    assert_eq!(stale.message, "File changed on disk. Reload before saving.");
}

#[tokio::test]
async fn explorer_never_overwrites_and_keeps_deleted_files() {
    let folder = temp_dir();
    let root = folder.to_path_buf();
    let change = |input| change_workspace_file(root.clone(), input);
    change(json!({ "operation": "create", "path": "dir", "directory": true }))
        .await
        .unwrap();
    change(json!({ "operation": "create", "path": "a", "directory": false }))
        .await
        .unwrap();
    write(&folder, "b", "keep");
    let taken = change(json!({ "operation": "rename", "path": "a", "destination": "b" }))
        .await
        .unwrap_err();
    assert_eq!(
        taken.message,
        "A file or folder with that name already exists."
    );
    for path in [".git/x", "../x", "."] {
        let refused = change(json!({ "operation": "create", "path": path, "directory": false }));
        assert!(refused.await.is_err(), "{path}");
    }
    assert!(
        change(json!({ "operation": "trash", "path": "b", "confirm": false }))
            .await
            .is_err()
    );
    change(json!({ "operation": "trash", "path": "b", "confirm": true }))
        .await
        .unwrap();
    let trash: Vec<_> = std::fs::read_dir(folder.join(".flecten/ide-trash"))
        .unwrap()
        .collect();
    // The deleted file, and the rule that keeps the trash out of commits.
    assert_eq!(trash.len(), 2);
    assert_eq!(
        std::fs::read_to_string(folder.join(".flecten/ide-trash/.gitignore")).unwrap(),
        "*\n"
    );
    assert!(!folder.join("b").exists());
}

#[tokio::test]
async fn lists_searches_and_replaces() {
    let folder = temp_dir();
    let root = folder.to_path_buf();
    // The test folder sits in an ignored folder of this repository.
    git(&folder, &["init", "-q"]);
    write(&folder, "src/a.ts", "İstanbul foo.bar Foo.Bar fooxbar\n");
    write(&folder, "node_modules/x/i.js", "foo.bar\n");
    write(&folder, "pnpm-lock.yaml", "foo.bar\n");
    let index = list_workspace_files(root.clone()).await.unwrap();
    assert_eq!(index.files, ["pnpm-lock.yaml", "src/a.ts"]);
    assert_eq!(index.directories, ["src"]);

    let found = search_workspace(root.clone(), json!({ "query": "foo.bar" }))
        .await
        .unwrap();
    let columns: Vec<_> = found.matches.iter().map(|m| (m.column, m.length)).collect();
    assert_eq!(columns, [(10, 7), (18, 7)]);
    let exact = json!({ "query": "Foo", "caseSensitive": true, "wholeWord": true });
    assert_eq!(
        search_workspace(root.clone(), exact)
            .await
            .unwrap()
            .matches
            .len(),
        1
    );

    let mut command = json!({ "action": "preview", "query": "foo.bar", "replacement": "$1" });
    let planned = replace_workspace(root.clone(), command.clone())
        .await
        .unwrap();
    assert_eq!(planned["files"][0]["count"], 2);
    command["action"] = "apply".into();
    command["files"] = planned["files"].clone();
    let applied = replace_workspace(root.clone(), command.clone())
        .await
        .unwrap();
    assert_eq!(applied["completed"], json!(["src/a.ts"]));
    assert_eq!(
        std::fs::read_to_string(folder.join("src/a.ts")).unwrap(),
        "İstanbul $1 $1 fooxbar\n"
    );
    let again = replace_workspace(root, command).await.unwrap();
    assert_eq!(
        again["errors"][0]["message"],
        "File changed after preview. Run the search again."
    );
}

#[tokio::test]
async fn git_panel_stages_and_commits_only_the_open_folder() {
    let folder = temp_dir();
    git(&folder, &["init", "-q", "-b", "main"]);
    git(&folder, &["config", "user.name", "T"]);
    git(&folder, &["config", "user.email", "t@example.com"]);
    git(&folder, &["config", "commit.gpgsign", "false"]);
    write(&folder, "nested/inside.txt", "a\n");
    write(&folder, "outside.txt", "b\n");
    let nested = folder.join("nested");
    let act = |input| workspace_git(nested.clone(), input);

    let status = act(json!({ "action": "status" })).await.unwrap();
    assert_eq!(status["branch"], "main");
    assert_eq!(
        status["entries"],
        json!([{ "path": "inside.txt", "index": "?", "worktree": "?" }])
    );
    let diff = act(json!({ "action": "diff", "path": "inside.txt", "staged": false }))
        .await
        .unwrap();
    assert_eq!(diff["text"], "a\n");
    act(json!({ "action": "stage", "path": "inside.txt" }))
        .await
        .unwrap();
    git(&folder, &["add", "outside.txt"]);
    let refused = act(json!({ "action": "commit", "message": "nested" }))
        .await
        .unwrap_err();
    assert!(
        refused
            .message
            .starts_with("Staged changes include files outside")
    );
    git(&folder, &["rm", "-q", "--cached", "outside.txt"]);
    let done = act(json!({ "action": "commit", "message": " nested " }))
        .await
        .unwrap();
    assert_eq!(done["entries"], json!([]));
}

#[tokio::test]
async fn a_huge_diff_is_cut() {
    let folder = temp_dir();
    git(&folder, &["init", "-q", "-b", "main"]);
    write(&folder, "big.txt", "line of a large file\n".repeat(40_000));
    git(&folder, &["add", "big.txt"]);
    let input = json!({ "action": "diff", "path": "big.txt", "staged": true });
    let diff = workspace_git(folder.to_path_buf(), input).await.unwrap();
    let length = diff["text"].as_str().unwrap().len();
    assert!((400_000..=512 * 1024).contains(&length), "{length}");
    assert_eq!(diff["truncated"], true);
}

#[tokio::test]
async fn a_rename_that_changes_the_case_works_and_never_replaces() {
    let folder = temp_dir();
    let rename = |from: &str, to: &str| {
        let input = json!({ "operation": "rename", "path": from, "destination": to });
        change_workspace_file(folder.to_path_buf(), input)
    };
    write(&folder, "readme.md", "mine");
    rename("readme.md", "README.md").await.unwrap();
    let names: Vec<_> = std::fs::read_dir(&*folder)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["README.md"]);
    write(&folder, "other.md", "other");
    assert!(rename("other.md", "README.md").await.is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("README.md", folder.join("link.md")).unwrap();
        assert!(rename("README.md", "link.md").await.is_err());
    }
}

#[tokio::test]
async fn a_text_about_pdfs_is_shown_and_found() {
    let folder = temp_dir();
    write(
        &folder,
        "notes.md",
        "# Docs\n\nCheck `%PDF-1.4`.\nUNIQUE_NEEDLE\n",
    );
    let shown = preview_file(folder.to_path_buf(), "notes.md".to_owned())
        .await
        .unwrap();
    assert!(!shown.binary && shown.text.contains("%PDF-1.4"));
}

#[tokio::test]
async fn keys_in_the_settings_file_are_not_shown() {
    let folder = temp_dir();
    let config = json!({ "providers": { "own": { "apiKey": "plain-key-1234", "headers": { "Authorization": "Bearer abcdefgh12345678" } } } });
    write(
        &folder,
        "flecten.config.json",
        serde_json::to_string_pretty(&config).unwrap(),
    );
    let shown = preview_file(folder.to_path_buf(), "flecten.config.json".to_owned())
        .await
        .unwrap();
    assert!(
        !shown.text.contains("plain-key-1234") && !shown.text.contains("abcdefgh12345678"),
        "{}",
        shown.text
    );
}

#[tokio::test]
async fn a_draft_stays_until_the_document_lets_it_go() {
    let folder = temp_dir();
    let drafts = folder.join("drafts");
    let keep = |input| keep_draft(drafts.clone(), input);
    keep(json!({ "path": "a.txt", "text": "typed", "hash": "h" }))
        .await
        .unwrap();
    keep(json!({ "path": "app/.env.local", "text": "KEY=secret", "hash": "h" }))
        .await
        .unwrap();
    let kept = list_drafts(drafts.clone()).await.unwrap();
    let paths: Vec<_> = kept.iter().map(|draft| draft.path.as_str()).collect();
    assert_eq!(paths, ["a.txt"]);
    assert_eq!(
        (kept[0].text.as_str(), kept[0].hash.as_str()),
        ("typed", "h")
    );
    keep(json!({ "path": "a.txt" })).await.unwrap();
    assert!(list_drafts(drafts.clone()).await.unwrap().is_empty());
}

#[tokio::test]
async fn the_tree_shows_what_is_on_disk_and_goes_into_inner_repositories() {
    let folder = temp_dir();
    git(&folder, &["init", "-q"]);
    write(&folder, "gone.txt", "a\n");
    write(&folder, "stays.txt", "a\n");
    git(&folder, &["add", "."]);
    std::fs::remove_file(folder.join("gone.txt")).unwrap();
    std::fs::create_dir(folder.join("inner")).unwrap();
    git(&folder.join("inner"), &["init", "-q"]);
    write(&folder, "inner/deep/file.txt", "needle\n");
    let index = list_workspace_files(folder.to_path_buf()).await.unwrap();
    assert_eq!(index.files, ["inner/deep/file.txt", "stays.txt"]);
}
