use std::sync::Arc;

use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_checkpoints::CheckpointStore;
use fl_ports::{CheckpointTarget, Checkpoints, RestoreOptions};
use fl_tools_fs::{read_tool, write_tool};
use serde_json::json;

use crate::support::{Quiet, context, put, run};

#[tokio::test]
async fn an_unread_or_changed_file_is_not_overwritten() {
    let dir = temp_dir();
    put(&dir, "a.txt", "one\r\ntwo\r\n");
    let context = context(&dir);
    let write = write_tool(Arc::new(Quiet));
    let args = json!({"path": "a.txt", "content": "one\nthree\n"});
    let unread = run(&write, args.clone(), &context).await;
    assert!(!unread.ok && unread.output.contains("two"), "{unread:?}");
    assert!(
        unread
            .error
            .is_some_and(|e| e.contains("was not read in this session"))
    );
    // The refusal showed the file, so the same call goes through.
    let written = run(&write, args, &context).await;
    assert_eq!(written.output, "Wrote a.txt (10 bytes, +1 -1).");
    let bytes = std::fs::read(dir.join("a.txt")).expect("the file");
    assert_eq!(bytes, b"one\r\nthree\r\n");
    put(&dir, "a.txt", "other");
    let changed = run(&write, json!({"path": "a.txt", "content": "x"}), &context).await;
    assert!(changed.output.contains("other"), "{changed:?}");
    assert!(
        changed
            .error
            .is_some_and(|e| e.contains("changed since it was read"))
    );
    let new = run(
        &write,
        json!({"path": "deep/new.txt", "content": "x"}),
        &context,
    )
    .await;
    assert!(new.ok, "{:?}", new.error);
    let data = new.data.expect("data");
    let shown = (&data["kind"], &data["state"], &data["add"]);
    assert_eq!(shown, (&json!("file"), &json!("A"), &json!(1)));
}

#[tokio::test]
async fn a_mark_at_the_start_stays_through_every_write() {
    let dir = temp_dir();
    put(&dir, "bom.ts", "\u{feff}const a = 1;\n");
    let context = context(&dir);
    run(&read_tool(false), json!({"path": "bom.ts"}), &context).await;
    let write = write_tool(Arc::new(Quiet));
    for content in ["const a = 20;\n", "const a = 30;\n"] {
        let done = run(
            &write,
            json!({"path": "bom.ts", "content": content}),
            &context,
        )
        .await;
        assert!(done.ok, "{:?}", done.error);
        let text = std::fs::read_to_string(dir.join("bom.ts")).expect("the file");
        assert_eq!(text, format!("\u{feff}{content}"));
    }
}

#[tokio::test]
async fn utf_16_keeps_its_encoding_after_a_read() {
    let dir = temp_dir();
    std::fs::write(dir.join("w.txt"), [0xff, 0xfe, b'a', 0]).expect("a file");
    let context = context(&dir);
    run(&read_tool(false), json!({"path": "w.txt"}), &context).await;
    let write = write_tool(Arc::new(Quiet));
    let first = run(&write, json!({"path": "w.txt", "content": "b"}), &context).await;
    let second = run(&write, json!({"path": "w.txt", "content": "c"}), &context).await;
    assert!(first.ok && second.ok, "{:?}", second.error);
    let bytes = std::fs::read(dir.join("w.txt")).expect("the file");
    assert_eq!(bytes, [0xff, 0xfe, b'c', 0]);
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_write_says_so_once() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir();
    let locked = dir.join("ro");
    std::fs::create_dir(&locked).expect("a folder");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).expect("a mode");
    let write = write_tool(Arc::new(Quiet));
    let args = json!({"path": "ro/n.txt", "content": "x"});
    let refused = run(&write, args, &context(&dir)).await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).expect("a mode");
    let error = refused.error.unwrap_or_default();
    assert_eq!(error.matches("Cannot write").count(), 1, "{error}");
}

#[cfg(unix)]
#[tokio::test]
async fn a_script_stays_executable() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir();
    let script = dir.join("run.sh");
    put(&dir, "run.sh", "echo old\n");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("a mode");
    let context = context(&dir);
    run(&read_tool(false), json!({"path": "run.sh"}), &context).await;
    let args = json!({"path": "run.sh", "content": "echo new\n"});
    assert!(run(&write_tool(Arc::new(Quiet)), args, &context).await.ok);
    let mode = std::fs::metadata(&script)
        .expect("the file")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_never_leads_a_write_out_of_the_project() {
    let (dir, outside) = (temp_dir(), temp_dir());
    put(&outside, "own.txt", "own\n");
    std::os::unix::fs::symlink(outside.join("own.txt"), dir.join("own.txt")).expect("a link");
    let args = json!({"path": "own.txt", "content": "x"});
    let refused = run(&write_tool(Arc::new(Quiet)), args, &context(&dir)).await;
    assert!(refused.error.expect("an error").contains("symbolic link"));
    assert_eq!(
        std::fs::read_to_string(outside.join("own.txt")).expect("a file"),
        "own\n"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_write_through_a_link_changes_the_file_behind_it_and_can_be_undone() {
    let dir = temp_dir();
    put(&dir, "AGENTS.md", "old\n");
    std::os::unix::fs::symlink("AGENTS.md", dir.join("CLAUDE.md")).expect("a link");
    let mut context = context(&dir);
    let store = Arc::new(CheckpointStore::new(&dir, None));
    context.checkpoints = Some(store.clone());
    run(&read_tool(false), json!({"path": "CLAUDE.md"}), &context).await;
    let args = json!({"path": "CLAUDE.md", "content": "new\n"});
    let written = run(&write_tool(Arc::new(Quiet)), args, &context).await;
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).expect("a file");
    let is_link = || std::fs::read_link(dir.join("CLAUDE.md")).is_ok();
    assert!(is_link() && read("AGENTS.md") == "new\n");

    let data = written.data.expect("data");
    let id = data["checkpointId"].as_str().expect("a checkpoint");
    let options = RestoreOptions::default();
    let restored = store.restore(id, CheckpointTarget::Before, options, Abort::new());
    restored.await.expect("restored");
    assert!(is_link() && read("AGENTS.md") == "old\n");
}
