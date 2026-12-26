use std::sync::Arc;
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_events::event::RunRole;
use fl_exec::{TerminalManager, default_terminal_settings};
use fl_ports::{TerminalLifecycle, TerminalStart, Terminals};
use fl_proto::terminal::{TerminalOwner, TerminalRole, TerminalStreamEvent};
use fl_workspace::IdeTerminal;
use serde_json::json;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::timeout;

fn hub(folder: &std::path::Path) -> (IdeTerminal, UnboundedReceiver<TerminalStreamEvent>) {
    let settings = || {
        let mut settings = default_terminal_settings();
        settings.shell = "/bin/sh".into();
        settings
    };
    let terminal = IdeTerminal::new(folder.to_path_buf(), Arc::new(settings));
    let (send, receive) = unbounded_channel();
    let listening = terminal.subscribe(Arc::new(move |event| {
        let _ = send.send(event.clone());
    }));
    listening.forget();
    (terminal, receive)
}

/// Reads what `tab` prints until `text` stands there.
async fn shows(receive: &mut UnboundedReceiver<TerminalStreamEvent>, tab: &str, text: &str) {
    let mut output = String::new();
    while !output.contains(text) {
        let event = timeout(Duration::from_secs(10), receive.recv()).await;
        if let Some(TerminalStreamEvent::Data { id, data, .. }) = event.expect("more output")
            && id == tab
        {
            output.push_str(&data);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tab_streams_output_and_runs_lines_only_where_safe() {
    let folder = temp_dir();
    let (terminal, mut receive) = hub(&folder);
    let made = terminal
        .command(json!({ "action": "create", "shell": "/bin/sh", "title": "Mine" }))
        .await
        .unwrap();
    let id = made.tab.unwrap().id;
    let refused = terminal
        .command(json!({ "action": "run", "id": id, "data": "true" }))
        .await
        .unwrap_err();
    assert_eq!(
        refused.message,
        "That tab was not opened by user_terminal_run. Leave out tab to run in a new one."
    );
    terminal
        .command(json!({ "action": "write", "id": id, "data": "echo al''ive\r" }))
        .await
        .unwrap();
    let mut output = String::new();
    while !output.contains("alive") {
        let event = timeout(Duration::from_secs(10), receive.recv())
            .await
            .unwrap()
            .unwrap();
        if let TerminalStreamEvent::Data { data, cursor, .. } = event {
            output.push_str(&data);
            assert!(cursor > 0);
        }
    }
    let read = terminal
        .command(json!({ "action": "read", "id": id }))
        .await
        .unwrap();
    assert!(read.data.contains("alive") && !read.reset);
    let tail = terminal
        .command(json!({ "action": "read", "id": id, "cursor": read.cursor }))
        .await
        .unwrap();
    assert!(!tail.reset);
    let refused = terminal
        .command(json!({ "action": "create", "cols": 1 }))
        .await
        .unwrap_err();
    assert_eq!(
        refused.message,
        "Invalid terminal command: cols: Expected a number from 10 to 500"
    );
    let closed = terminal
        .command(json!({ "action": "close", "id": id }))
        .await
        .unwrap();
    assert!(closed.tabs.unwrap().is_empty());
    terminal.dispose().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_person_stops_a_program_and_names_and_closes_tabs() {
    let folder = temp_dir();
    let (terminal, mut receive) = hub(&folder);
    let run = |command| {
        let terminal = &terminal;
        async move { terminal.command(command).await.unwrap() }
    };
    let titles = || -> Vec<String> { terminal.tabs().into_iter().map(|tab| tab.title).collect() };
    let mut ids = Vec::new();
    for title in ["Main shell", "Logs"] {
        let made = run(json!({ "action": "create", "cols": 110, "rows": 30, "title": title }));
        ids.push(made.await.tab.unwrap().id);
    }
    assert_eq!(titles(), ["Main shell", "Logs"]);
    let write = |data: &str| run(json!({ "action": "write", "id": ids[0], "data": data }));
    write("echo star''ted; sleep 60\r").await;
    shows(&mut receive, &ids[0], "started").await;
    write("\u{3}").await;
    write("echo al''ive\r").await;
    shows(&mut receive, &ids[0], "alive").await;
    run(json!({ "action": "rename", "id": ids[0], "title": "Dev shell" })).await;
    run(json!({ "action": "close", "id": ids[1] })).await;
    assert_eq!(titles(), ["Dev shell"]);
    terminal.dispose().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_person_types_into_the_terminal_of_an_agent_and_closes_it() {
    let folder = temp_dir();
    let (terminal, mut receive) = hub(&folder);
    let manager = TerminalManager::new(default_terminal_settings());
    let start = TerminalStart {
        cwd: folder.to_path_buf(),
        shell: Some("/bin/sh".into()),
        ..TerminalStart::default()
    };
    let session = manager.create("server", start).unwrap();
    let agents = manager.clone();
    let created = TerminalLifecycle::Created {
        session_id: "s-agent".into(),
        role: Some(RunRole::Worker),
        id: "server".into(),
        title: Some("Dev Server".into()),
        session,
        close: Arc::new(move || {
            let agents = agents.clone();
            Box::pin(async move {
                agents.close("server").await;
                Ok(())
            })
        }),
    };
    terminal.attach_agent(created, &[]);
    let tab = terminal.tabs().remove(0);
    assert_eq!(
        (tab.owner, tab.role),
        (TerminalOwner::Agent, Some(TerminalRole::Worker))
    );
    assert_eq!(
        (tab.title.as_str(), tab.pty_id.as_str()),
        ("Dev Server", "server")
    );
    let typed = json!({ "action": "write", "id": tab.id, "data": "echo by''hand\r" });
    terminal.command(typed).await.unwrap();
    shows(&mut receive, &tab.id, "byhand").await;
    terminal
        .command(json!({ "action": "close", "id": tab.id }))
        .await
        .unwrap();
    assert!(manager.get("server").is_none() && terminal.tabs().is_empty());
}

/// Whether a program holds a terminal can be told only where the system says so.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_leaves_a_busy_tab_and_typed_text_alone() {
    let folder = temp_dir();
    let (terminal, mut receive) = hub(&folder);
    let run = |command| terminal.command(command);
    let made = run(json!({ "action": "create", "agent": true }))
        .await
        .unwrap();
    let id = made.tab.unwrap().id;
    let line = |data: &str| json!({ "action": "run", "id": id, "data": data });
    let write = |data: &str| json!({ "action": "write", "id": id, "data": data });
    let at_prompt = || async {
        for _ in 0..200 {
            let tabs = run(json!({ "action": "list" }))
                .await
                .unwrap()
                .tabs
                .unwrap();
            if tabs[0].busy == Some(false) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the shell never came back to its prompt");
    };
    at_prompt().await;
    run(write("echo rea''dy\r")).await.unwrap();
    shows(&mut receive, &id, "ready").await;
    at_prompt().await;
    run(write("rm -rf ")).await.unwrap();
    let refused = run(line("echo no")).await.unwrap_err().message;
    assert!(refused.contains("typed text"), "{refused}");
    run(write("\u{3}")).await.unwrap();
    // The shell drops input that arrives while it handles the interrupt.
    tokio::time::sleep(Duration::from_millis(300)).await;
    run(line("echo sta''rted; sleep 20")).await.unwrap();
    shows(&mut receive, &id, "started").await;
    let refused = run(line("echo no")).await.unwrap_err().message;
    assert!(refused.contains("program is running"), "{refused}");
    run(json!({ "action": "stop", "id": id })).await.unwrap();
    terminal.dispose().await;
}
