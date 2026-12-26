use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_exec::TerminalManager;
use fl_ports::{
    KillSignal, TerminalEvent, TerminalLimits, TerminalSession, TerminalStart, Terminals,
};

use crate::support::{alive, confinement, manager, number_after, record, until, until_dead};

fn at(cwd: &Path) -> TerminalStart {
    TerminalStart {
        cwd: cwd.to_owned(),
        ..TerminalStart::default()
    }
}

fn open(manager: &TerminalManager, start: TerminalStart) -> Arc<dyn TerminalSession> {
    manager.create("main", start).unwrap()
}

async fn shows(session: &Arc<dyn TerminalSession>, text: &str) {
    until(text, || session.snapshot().plain_text.contains(text)).await;
}

async fn ended(session: &Arc<dyn TerminalSession>) {
    until("the end of the terminal", || !session.snapshot().running).await;
}

#[tokio::test]
async fn a_shell_keeps_its_state_and_reads_what_is_typed() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let session = open(&manager, at(&dir));
    session.write("cd /usr && export KEPT=kept\n").unwrap();
    let cursor = session.output_cursor();
    session
        .write("pwd; echo K=$KEPT; printf 'DONE_%s\\n' ONE\n")
        .unwrap();
    shows(&session, "DONE_ONE").await;
    let text = session.snapshot().plain_text;
    assert!(
        text.contains("\n/usr\n") && text.contains("K=kept"),
        "{text}"
    );
    assert!(session.output_cursor() > cursor);
    assert!(session.output_since(cursor).contains("DONE_ONE"));

    session
        .write("read -r answer; printf 'GOT:%s\\n' \"$answer\"\n")
        .unwrap();
    session.write("hello terminal\n").unwrap();
    shows(&session, "GOT:hello terminal").await;
    manager.close_all().await;
}

#[tokio::test]
async fn a_new_size_reaches_the_program() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let start = TerminalStart {
        cols: Some(80),
        rows: Some(24),
        ..at(&dir)
    };
    let session = open(&manager, start);
    session.resize(120, 40).unwrap();
    session.write("stty size\n").unwrap();
    shows(&session, "40 120").await;
    let snapshot = session.snapshot();
    assert_eq!((snapshot.cols, snapshot.rows), (120, 40));
    assert!(session.resize(0, 40).is_err());
    manager.close_all().await;
}

#[tokio::test]
async fn the_end_of_a_shell_ends_its_children() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let session = open(&manager, at(&dir));
    session
        .write("sleep 60 & printf 'TREE_%s:%s.\\n' READY $!\n")
        .unwrap();
    shows(&session, "TREE_READY:").await;
    let child = number_after(&session.snapshot().plain_text, "TREE_READY:").unwrap();
    assert!(alive(child));
    session.kill(KillSignal::Kill);
    ended(&session).await;
    until_dead(child).await;
    assert_eq!(session.snapshot().signal.as_deref(), Some("SIGKILL"));
    session.write("nobody reads this\n").unwrap();

    // An interactive shell ignores the polite signal, so a close must not wait for it.
    manager.close("main").await;
    let again = open(&manager, at(&dir));
    let pid = again.pid().unwrap();
    tokio::time::timeout(Duration::from_secs(5), manager.close("main"))
        .await
        .unwrap();
    until_dead(pid).await;
    assert!(manager.get("main").is_none());
}

#[tokio::test]
async fn the_last_output_comes_before_the_end() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let session = open(&manager, at(&dir));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    session
        .on_event(Arc::new(move |event| {
            log.lock().unwrap().push(event.clone())
        }))
        .forget();
    session
        .write("seq 1 400; printf 'LAST_%s\\n' LINE; exit 3\n")
        .unwrap();
    ended(&session).await;
    until("the event of the end", || {
        matches!(
            seen.lock().unwrap().last(),
            Some(TerminalEvent::Exit { .. })
        )
    })
    .await;
    let snapshot = session.snapshot();
    assert!(
        snapshot.plain_text.contains("LAST_LINE"),
        "{}",
        snapshot.plain_text
    );
    assert_eq!(snapshot.exit_code, Some(3));
    let end = TerminalEvent::Exit {
        exit_code: Some(3),
        signal: None,
        timed_out: false,
    };
    assert_eq!(seen.lock().unwrap().last(), Some(&end));
    manager.close_all().await;
}

#[tokio::test]
async fn limits_end_a_terminal() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let start = TerminalStart {
        timeout: Some(Duration::from_millis(100)),
        ..at(&dir)
    };
    let session = open(&manager, start);
    session.write("sleep 60\n").unwrap();
    ended(&session).await;
    assert!(session.snapshot().timed_out);
    manager.close("main").await;

    let start = TerminalStart {
        limits: Some(TerminalLimits {
            max_processes: 5,
            max_memory_bytes: 1 << 30,
            ports: None,
        }),
        ..at(&dir)
    };
    let session = open(&manager, start);
    session
        .write("for i in 1 2 3 4 5 6 7 8; do sleep 60 & done\n")
        .unwrap();
    ended(&session).await;
    assert!(session.snapshot().error.unwrap().contains("process count"));
}

#[tokio::test]
async fn a_command_sees_only_the_allowed_environment() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let start = TerminalStart {
        env: [("EXPLICIT".to_owned(), "ok".to_owned())].into(),
        ..at(&dir)
    };
    let session = open(&manager, start);
    session
        .write("echo \"[${CARGO_MANIFEST_DIR:-missing}] [$EXPLICIT] END\"\n")
        .unwrap();
    shows(&session, "[missing] [ok] END").await;
    manager.close_all().await;
}

#[tokio::test]
async fn long_output_loses_its_start_and_says_so() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let start = TerminalStart {
        scrollback: Some(4),
        ansi: Some(false),
        ..at(&dir)
    };
    let session = open(&manager, start);
    session
        .write("printf '1\\n2\\n3\\n4\\n5\\n6\\n'; printf '\\033[3'; sleep 0.1; printf '1mTRUNC_%s\\n' END\n")
        .unwrap();
    shows(&session, "TRUNC_END").await;
    let snapshot = session.snapshot();
    assert!(snapshot.truncated && snapshot.dropped_lines > 0);
    assert!(snapshot.truncation_marker.is_some());
    assert!(snapshot.output.contains("output truncated"));
    assert!(!snapshot.output.contains('\u{1b}'), "{:?}", snapshot.output);
    manager.close_all().await;
}

#[tokio::test]
async fn a_terminal_that_cannot_open_is_an_error() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let events = record(&manager);
    let missing = TerminalStart {
        shell: Some("flecten-missing-shell".to_owned()),
        ..at(&dir)
    };
    let error = manager.create("main", missing).err().unwrap();
    assert!(
        error.message.contains("Shell not found"),
        "{}",
        error.message
    );
    let error = manager.create("main", at(&dir.join("gone"))).err().unwrap();
    assert!(
        error.message.contains("Folder not found"),
        "{}",
        error.message
    );
    assert!(events.lock().unwrap().is_empty() && manager.list().is_empty());

    let titled = TerminalStart {
        title: Some("Server".to_owned()),
        ..at(&dir)
    };
    open(&manager, titled);
    assert!(manager.create("main", at(&dir)).is_err());
    manager.close("other").await;
    manager.close("main").await;
    let expected = ["created main Some(\"Server\")", "closed main"];
    assert_eq!(*events.lock().unwrap(), expected);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_program_that_waits_for_input_is_seen() {
    let dir = temp_dir();
    let mut starts = vec![at(&dir)];
    if let Some(sandbox) = confinement(&dir) {
        starts.push(TerminalStart {
            sandbox: Some(Arc::new(sandbox)),
            ..at(&dir)
        });
    }
    for start in starts {
        let confined = start.sandbox.is_some();
        let manager = manager(|_| {});
        let session = open(&manager, start);
        for program in ["cat", "head -n 1", "sh -c 'read -r line'"] {
            session
                .write(&format!("echo READY_{program}; {program}\n"))
                .unwrap();
            // The next command goes to the shell only after the program has ended.
            for waits in [true, false] {
                if !waits {
                    session.write("\u{4}\n").unwrap();
                }
                let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
                while session.waits_for_input().await != waits {
                    assert!(
                        tokio::time::Instant::now() < deadline,
                        "{program}, confined: {confined}, waits: {waits}: {}",
                        session.snapshot().plain_text
                    );
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }
        }
        session.write("sleep 1; echo SLEPT\n").unwrap();
        manager.close_all().await;
    }
}

#[tokio::test]
async fn a_confined_terminal_is_a_terminal() {
    let (dir, outside) = (temp_dir(), temp_dir());
    let Some(sandbox) = confinement(&dir) else {
        return;
    };
    let manager = manager(|_| {});
    let start = TerminalStart {
        sandbox: Some(Arc::new(sandbox)),
        ..at(&dir)
    };
    let session = open(&manager, start);
    let away = outside.join("away");
    session
        .write(&format!(
            "touch here; touch '{}' || printf 'REF%s\\n' USED; tty\n",
            away.display()
        ))
        .unwrap();
    shows(&session, "REFUSED").await;
    shows(&session, "/dev/").await;
    assert!(dir.join("here").exists() && !away.exists());
    let pid = session.pid().unwrap();
    manager.close_all().await;
    until_dead(pid).await;
}
