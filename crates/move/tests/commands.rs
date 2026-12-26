//! The order of the `chat.move.*` commands. The check runs in a child of the test binary, because a
//! runtime takes its profile from the environment.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_move::{mark_path, move_commands, read_mark};
use fl_ports::{CommandInput, MoveHost};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::support::{SESSION, chat, computer, git, move_chat, move_id};

/// Work of the chat that ends only when the test says so.
struct Busy {
    inner: Arc<dyn MoveHost>,
    packing: Arc<Notify>,
    go_on: Arc<Notify>,
}

impl MoveHost for Busy {
    fn cwd(&self) -> PathBuf {
        self.inner.cwd()
    }
    fn trusted(&self) -> bool {
        false
    }
    fn is_lines_home(&self) -> bool {
        false
    }
    fn is_working(&self, _: &str) -> bool {
        false
    }
    fn release(&self, _: &str) -> BoxFuture<'static, Result<()>> {
        let (packing, go_on) = (self.packing.clone(), self.go_on.clone());
        Box::pin(async move {
            packing.notify_one();
            go_on.notified().await;
            Ok(())
        })
    }
    fn delete_session(&self, session_id: &str) -> BoxFuture<'static, Result<()>> {
        self.inner.delete_session(session_id)
    }
    fn repository_of(&self, path: PathBuf) -> BoxFuture<'static, Option<String>> {
        self.inner.repository_of(path)
    }
}

#[test]
fn works_with_a_home_of_its_own() {
    let profile = fl_base::testing::temp_dir();
    std::fs::write(profile.join(".gitconfig"), "[core]\n\tautocrlf = true\n").unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["commands::inside_", "--ignored", "--nocapture"])
        .env("FLECTEN_PROFILE", &*profile)
        .env("HOME", &*profile)
        .env("USERPROFILE", &*profile)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("GIT_CONFIG_GLOBAL")
        .status()
        .unwrap();
    assert!(status.success());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "run by works_with_a_home_of_its_own"]
async fn inside_a_home_that_converts_line_endings_plain_files_stay() {
    if std::env::var_os("FLECTEN_PROFILE").is_none() {
        return;
    }
    let (here, there) = (computer(), computer());
    let probe = Command::new("git")
        .args(["config", "--global", "core.autocrlf"])
        .output()
        .unwrap();
    assert_eq!(probe.stdout, b"true\n");
    let write = |at: &PathBuf, files: [(&str, &str); 2]| {
        for (name, text) in files {
            std::fs::write(at.join(name), text).unwrap();
        }
    };
    let read = |at: &PathBuf| {
        ["unix", "mixed"].map(|name| std::fs::read_to_string(at.join(name)).unwrap())
    };
    let first = ["plain\nlines\n", "plain\nwindows\r\n"];
    write(&here.project, [("unix", first[0]), ("mixed", first[1])]);
    chat(&here);
    move_chat(&here, &there).await.unwrap();
    assert_eq!(read(&there.project), first);
    let edited = ["windows\r\nnow\r\n", "from there\r\nand\n"];
    write(&there.project, [("unix", edited[0]), ("mixed", edited[1])]);
    move_chat(&there, &here).await.unwrap();
    assert_eq!(read(&here.project), edited);
}

#[tokio::test]
#[ignore = "run by works_with_a_home_of_its_own"]
async fn inside_a_runtime_a_chat_that_stays_is_free_again() {
    if std::env::var_os("FLECTEN_PROFILE").is_none() {
        return;
    }
    let here = computer();
    git(&here.project, &["init", "-q", "-b", "main"]);
    std::fs::write(here.project.join("one"), "1\n").unwrap();
    git(&here.project, &["add", "-A"]);
    git(&here.project, &["commit", "-qm", "first"]);
    chat(&here);
    let (packing, go_on) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let host = Busy {
        inner: here.host.clone(),
        packing: packing.clone(),
        go_on: go_on.clone(),
    };
    let table = move_commands(Arc::new(host));
    let id = move_id();
    let call = |command: Value| table.call(CommandInput::parse(command).unwrap());
    let pack = call(json!({
        "type": "chat.move.pack", "requestId": "r1", "sessionId": SESSION, "moveId": id, "known": [],
        "to": { "location": null, "name": "There" },
    }));
    let settle = async {
        packing.notified().await;
        let settle = call(json!({
            "type": "chat.move.settle", "requestId": "r2", "sessionId": SESSION, "moveId": id, "outcome": "stayed",
        }));
        tokio::pin!(settle);
        // The settle gets every chance to overtake the packing that waits.
        let early = tokio::time::timeout(std::time::Duration::from_millis(300), &mut settle).await;
        assert!(early.is_err(), "settled while it was packed");
        assert!(read_mark(&here.project, SESSION).unwrap().is_some());
        go_on.notify_one();
        settle.await
    };
    let (packed, settled) = tokio::join!(pack, settle);
    packed.unwrap();
    settled.unwrap();
    assert!(!mark_path(&here.project, SESSION).unwrap().exists());
}
