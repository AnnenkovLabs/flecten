use std::sync::Arc;

use fl_base::testing::temp_dir;
use serde_json::json;

use crate::support::{context, edit, patch, seen, text};

#[tokio::test]
async fn edits_keep_mixed_endings() {
    let dir = temp_dir();
    let context = context(&dir);
    seen(&context, "m", "\u{feff}a\r\nb\nc\r\nd\n");
    let args = json!({ "path": "m", "oldString": "a\nb\nc", "newString": "a\nnew\nb\nc" });
    let done = edit(&context, args).await;
    assert!(done.ok, "{:?}", done.error);
    assert_eq!(text(&context, "m"), "\u{feff}a\r\nnew\r\nb\nc\r\nd\n");
    let done = patch(&context, "*** Update File: m\n@@\n-a\n+A\n new").await;
    assert!(done.ok, "{:?}", done.error);
    assert_eq!(text(&context, "m"), "\u{feff}A\r\nnew\r\nb\nc\r\nd\n");
}

#[tokio::test]
async fn every_line_keeps_its_own_ending() {
    let mixed = "\u{feff}a\r\nb\nc\r\nd\n";
    let cases = [
        (mixed, "a\nb\nc", "a\nb\nC", "\u{feff}a\r\nb\nC\r\nd\n"),
        (mixed, "a\nb\nc", "A\nB\nc", "\u{feff}A\r\nB\nc\r\nd\n"),
        (mixed, "a\nb\nc", "b\nc", "\u{feff}b\nc\r\nd\n"),
        ("a\r\nb\n", "a\nb\n", "a\nb", "a\r\nb"),
        ("a\r\nb\nc", "a\nb\nc", "a\nb\nc\n", "a\r\nb\nc\r\n"),
        ("a\r\nb\nc\r\n", "b", "B", "a\r\nB\nc\r\n"),
        (
            "one\r\ntwo\r\nthree\r\n",
            "one\ntwo",
            "ONE\nTWO",
            "ONE\r\nTWO\r\nthree\r\n",
        ),
    ];
    let dir = temp_dir();
    let context = context(&dir);
    for (body, old, new, expected) in cases {
        seen(&context, "m", body);
        let done = edit(
            &context,
            json!({ "path": "m", "oldString": old, "newString": new }),
        )
        .await;
        assert!(done.ok, "{old:?}: {:?}", done.error);
        assert_eq!(text(&context, "m"), expected, "{old:?} to {new:?}");
    }

    seen(&context, "m", "one\r\ntwo\r\nthree\r\n");
    let hunks = json!([{ "oldString": "one", "newString": "ONE" }, { "oldString": "three", "newString": "THREE" }]);
    let done = edit(&context, json!({ "path": "m", "edits": hunks })).await;
    assert!(done.output.contains("2 replacement(s)"), "{done:?}");
    assert_eq!(text(&context, "m"), "ONE\r\ntwo\r\nTHREE\r\n");
    let both = json!({ "path": "m", "oldString": "ONE", "newString": "1", "edits": hunks });
    assert!(
        edit(&context, both)
            .await
            .error
            .expect("an error")
            .contains("either")
    );

    let lines: Vec<String> = (0..2100).map(|index| format!("line {index}")).collect();
    let body: String = lines
        .iter()
        .enumerate()
        .map(|(index, line)| line.clone() + ["\r\n", "\n"][index % 2])
        .collect();
    seen(&context, "m", &body);
    let old = lines.join("\n");
    let refused = edit(
        &context,
        json!({ "path": "m", "oldString": old, "newString": old.to_uppercase() }),
    )
    .await;
    assert!(
        refused
            .error
            .expect("an error")
            .contains("smaller exact edits")
    );
    assert_eq!(text(&context, "m"), body);
}

#[tokio::test]
async fn edit_takes_hash_lines_and_refuses_overlaps_and_foreign_bytes() {
    let dir = temp_dir();
    let context = context(&dir);
    seen(&context, "a", "one\ntwo\n");
    let start = format!("2:{}", fl_tool_util::hash_line("two"));
    let args =
        json!({ "path": "a", "hashEdits": [{ "op": "replace", "start": start, "content": "2" }] });
    let done = edit(&context, args).await;
    assert!(
        done.output.contains("1 hashline edit(s) (hashline)"),
        "{done:?}"
    );

    let overlap = json!({ "path": "a", "edits": [
        { "oldString": "one\n2", "newString": "x" }, { "oldString": "2", "newString": "y" },
    ] });
    let refused = edit(&context, overlap).await;
    assert!(
        refused
            .error
            .expect("an error")
            .starts_with("Hunk 2 overlaps hunk 1")
    );

    seen(&context, "latin", b"caf\xe9 one\n");
    let args = json!({ "path": "latin", "oldString": "one", "newString": "two" });
    assert!(!edit(&context, args).await.ok);
    assert_eq!(
        std::fs::read(dir.join("latin")).expect("bytes"),
        b"caf\xe9 one\n"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn modes_and_links_survive_changes_and_links_cannot_lead_out() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let dir = temp_dir();
    let outside = temp_dir();
    let context = context(&dir);
    seen(&context, "run.sh", "old\n");
    let script = dir.join("run.sh");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("a mode");
    symlink(&script, dir.join("link")).expect("a link");
    context
        .reads
        .record(&dir.join("link").to_string_lossy(), "old\n");
    let done = edit(
        &context,
        json!({ "path": "link", "oldString": "old", "newString": "new" }),
    )
    .await;
    assert!(done.ok, "{:?}", done.error);
    assert!(
        std::fs::symlink_metadata(dir.join("link"))
            .expect("link")
            .is_symlink()
    );

    context.reads.record(&script.to_string_lossy(), "new\n");
    let done = patch(&context, "*** Update File: run.sh\n*** Move to: moved.sh").await;
    assert!(done.ok, "{:?}", done.error);
    let mode = std::fs::metadata(dir.join("moved.sh"))
        .expect("moved")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);

    symlink(&*outside, dir.join("away")).expect("a link");
    let refused = patch(&context, "*** Add File: away/escaped\n+no").await;
    assert!(refused.error.expect("an error").contains("symbolic link"));
    assert!(!outside.join("escaped").exists());
    std::fs::write(outside.join("own.txt"), "own\n").expect("a file");
    symlink(outside.join("own.txt"), dir.join("own.txt")).expect("a link");
    context
        .reads
        .record(&dir.join("own.txt").to_string_lossy(), "own\n");
    let args = json!({ "path": "own.txt", "oldString": "own", "newString": "hacked" });
    assert!(
        edit(&context, args)
            .await
            .error
            .expect("an error")
            .contains("symbolic link")
    );
    assert_eq!(
        std::fs::read_to_string(outside.join("own.txt")).expect("a file"),
        "own\n"
    );
}

#[tokio::test]
async fn a_patch_changes_every_file_or_none() {
    let dir = temp_dir();
    let context = context(&dir);
    seen(&context, "a", "keep\n");
    let utf16: Vec<u8> = [0xff, 0xfe]
        .into_iter()
        .chain("hello\nworld\n".encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    seen(&context, "b", &utf16);

    let bad = "*** Add File: new\n+n\n*** Update File: a\n@@\n-keep\n+changed\n*** Update File: b\n@@\n-missing\n+x";
    let refused = patch(&context, bad).await;
    assert!(refused.error.expect("an error").contains("does not match"));
    assert_eq!(text(&context, "a"), "keep\n");
    assert!(!dir.join("new").exists());

    let good =
        "*** Add File: sub/new\n+n\n*** Delete File: a\n*** Update File: b\n@@\n-world\n+there";
    let done = patch(&context, good).await;
    assert!(done.ok, "{:?}", done.error);
    assert!(
        done.output
            .starts_with("Applied patch to 3 file(s) (+2 -2)\nA sub/new (+1 -0)"),
        "{}",
        done.output
    );
    assert!(!dir.join("a").exists());
    let bytes = std::fs::read(dir.join("b")).expect("bytes");
    assert!(bytes.starts_with(&[0xff, 0xfe, b'h', 0]));
    assert_eq!(std::fs::read_dir(&*dir).expect("a folder").count(), 2);
    // What was written counts as read.
    let again = patch(&context, "*** Update File: b\n@@\n-there\n+again").await;
    assert!(again.ok, "{:?}", again.error);
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_edit_says_so_once() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir();
    let locked = dir.join("ro");
    std::fs::create_dir(&locked).expect("a folder");
    let context = context(&dir);
    seen(&context, "ro/c.txt", "one\n");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).expect("a mode");
    let args = json!({"path": "ro/c.txt", "oldString": "one", "newString": "two"});
    let refused = edit(&context, args).await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).expect("a mode");
    let error = refused.error.unwrap_or_default();
    assert_eq!(error.matches("Cannot write").count(), 1, "{error}");
}

#[cfg(unix)]
#[tokio::test]
async fn a_pipe_is_refused_before_anything_waits_for_it() {
    let dir = temp_dir();
    let context = context(&dir);
    let made = std::process::Command::new("mkfifo")
        .arg(dir.join("pipe"))
        .status();
    assert!(made.is_ok_and(|status| status.success()));
    let edited = edit(
        &context,
        json!({ "path": "pipe", "oldString": "a", "newString": "b" }),
    )
    .await;
    let write = fl_tools_fs::write_tool(std::sync::Arc::new(crate::support::Quiet));
    let written =
        crate::support::run(write, json!({ "path": "pipe", "content": "x" }), &context).await;
    for refused in [edited, written] {
        assert!(
            refused
                .error
                .is_some_and(|error| error.contains("not a regular file"))
        );
    }
}

#[tokio::test]
async fn a_file_outside_the_project_leaves_the_others_their_checkpoint() {
    let dir = temp_dir();
    let outside = temp_dir();
    let store = Arc::new(fl_checkpoints::CheckpointStore::new(&dir, None));
    let mut context = context(&dir);
    context.checkpoints = Some(store.clone());
    context.authorized_external_paths = vec![outside.to_path_buf()].into();
    let far = outside.join("far.txt");
    let sections = format!(
        "*** Add File: near.txt\n+a\n*** Add File: {}\n+b",
        far.display()
    );
    let done = patch(&context, &sections).await;
    assert!(done.ok, "{:?}", done.error);
    assert!(
        done.output.contains("No checkpoint for files outside"),
        "{}",
        done.output
    );
    let saved = fl_ports::Checkpoints::list(&*store).await.expect("a list");
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].files[0].path, "near.txt");
}
