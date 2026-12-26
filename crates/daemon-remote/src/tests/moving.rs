//! Moving Lines to a server.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fl_base::testing::temp_dir;
use fl_base::{BoxFuture, Result};
use serde_json::{Value, json};

use crate::server::lines_import::{Import, ImportHost, LinesImport};
use crate::server::migrate::{MigrateSend, migrate_lines, pieces};
use crate::server::tree_digest::tree_digest;

#[derive(Default)]
struct Host(AtomicBool);

impl ImportHost for Host {
    fn refused(&self) -> Result<bool> {
        Ok(false)
    }
    fn stop_lines(&self) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn start_lines(&self) -> BoxFuture<'static, Result<()>> {
        self.0.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }
    fn migrated(&self) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn send(import: Arc<LinesImport>, broken: bool) -> MigrateSend {
    Arc::new(move |command: Value| {
        let import = Arc::clone(&import);
        Box::pin(async move {
            if command["type"] != "server.import" {
                return Ok(json!({}));
            }
            if broken && command.get("done").is_some() {
                return Err(fl_base::Error::invalid("the link broke"));
            }
            import.run(Import::parse(command).unwrap()).await
        })
    })
}

#[tokio::test]
async fn lines_move_intact_and_only_then_is_the_local_folder_renamed() {
    let local = temp_dir();
    let server = temp_dir();
    // An emoji across the chunk limit must not be cut in half.
    let long = format!("{}\u{1f600}tail", "a".repeat(499_999));
    write(&local.join("lines/main/journal.jsonl"), &long);
    write(&local.join("lines/lines.json"), "[]");
    write(&local.join("atlas/lines/page.md"), "");
    write(&server.join("lines/old.json"), "old");
    let expected = tree_digest(&local).unwrap();
    let host = Arc::new(Host::default());
    let import = Arc::new(LinesImport::new(server.to_owned(), host.clone()));

    let broken = migrate_lines(local.to_owned(), send(import.clone(), true)).await;
    assert!(broken.is_err());
    assert!(local.join("lines/lines.json").exists());

    // Not text: it cannot arrive as it is, so nothing may move.
    let binary = local.join("lines/bad.bin");
    std::fs::write(&binary, [0xff, 0xfe, 0x41]).unwrap();
    let damaged = migrate_lines(local.to_owned(), send(import.clone(), false))
        .await
        .unwrap_err();
    assert!(
        damaged.message.contains("did not arrive intact"),
        "{damaged}"
    );
    assert!(local.join("lines/lines.json").exists() && server.join("lines/old.json").exists());
    std::fs::remove_file(binary).unwrap();

    migrate_lines(local.to_owned(), send(import, false))
        .await
        .unwrap();
    assert!(!local.join("lines").exists());
    assert_eq!(tree_digest(&server).unwrap(), expected);
    assert!(host.0.load(Ordering::SeqCst));
    let kept = std::fs::read_dir(&server)
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .any(|name| name.starts_with("lines.before-import-"));
    assert!(kept);
}

#[tokio::test]
async fn a_chunk_cannot_write_outside_the_moved_folders() {
    let server = temp_dir();
    let import = LinesImport::new(server.to_owned(), Arc::new(Host::default()));
    for path in [
        "../x",
        "lines",
        "lines/../../x",
        "/etc/x",
        "atlas/other/x",
        "lines\\..\\x",
    ] {
        let command = json!({ "files": [{ "path": path, "content": "x" }], "begin": true });
        let refused = import.run(Import::parse(command).unwrap()).await;
        assert!(refused.is_err(), "{path}");
    }
    assert!(!server.join("x").exists());
    let early = Import::parse(json!({ "files": [] })).unwrap();
    assert!(import.run(early).await.is_err());
}

#[test]
fn pieces_never_split_a_character() {
    assert_eq!(pieces("ab\u{1f600}c", 3), ["ab", "\u{1f600}c"]);
    assert_eq!(pieces("", 3), [""]);
}
