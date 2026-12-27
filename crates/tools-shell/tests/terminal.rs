use std::sync::Arc;

use fl_tools_shell::terminal_tool;
use serde_json::{Value, json};

use fl_events::ToolResult;
use fl_policy::Protection;

use crate::support::{Card, Snapshots, data, pid_in, place, place_with, until, until_dead};

/// Whether a command printed `lines`. A terminal also shows what was typed into it, and dash puts
/// the first line right behind its prompts.
fn printed(result: &ToolResult, lines: &str) -> bool {
    let output = data(result, "output").as_str().unwrap_or_default();
    let output = format!("{output}\n");
    ["\n", "> > "]
        .iter()
        .any(|before| output.contains(&format!("{before}{lines}\n")))
}

#[tokio::test]
async fn a_terminal_keeps_its_state_between_commands() {
    let mut place = place();
    let card = Arc::new(Card::default());
    place.context.progress = Some(card.clone());
    let terminal = terminal_tool();
    let run = json!({ "op": "run", "command": "KEPT=here; printf hello" });
    let first = place.call(&terminal, run).await;
    assert!(first.ok, "{first:?}");
    assert!(printed(&first, "hello"), "{first:?}");
    for (key, value) in [
        ("kind", json!("terminal")),
        ("id", json!("default")),
        ("running", json!(true)),
        ("exitCode", json!(0)),
        ("timedOut", json!(false)),
        ("waitingForInput", json!(false)),
        ("aborted", json!(false)),
        ("command", json!("KEPT=here; printf hello")),
    ] {
        assert_eq!(data(&first, key), &value, "{key}");
    }
    assert!(card.0.lock().unwrap().contains("hello"));
    let next = json!({ "op": "run", "command": "echo \"$KEPT\"; false" });
    let next = place.call(&terminal, next).await;
    assert!(printed(&next, "here"), "{next:?}");
    assert_eq!(next.error.as_deref(), Some("Command exited with code 1"));
    let listed = place.call(&terminal, json!({ "op": "list" })).await;
    assert_eq!(
        listed.output,
        format!("default: running {}", place.dir.display())
    );
}

#[tokio::test]
async fn a_secret_in_pieces_and_colours_stays_off_the_card_of_a_terminal() {
    let mut place = place();
    let card = Arc::new(Card::default());
    place.context.progress = Some(card.clone());
    place.context.provider_protection = Some(Arc::new(Protection::new(&Value::Null)));
    let rest = "a".repeat(32);
    let command =
        format!("printf '\\033[31mnpm_aaaa\\033['; sleep 0.1; printf '31m{rest}\\033[0m\\n'");
    let run = json!({ "op": "run", "command": command });
    place.call(&terminal_tool(), run).await;
    let shown = card.0.lock().unwrap().clone();
    assert!(shown.contains("[[secret_"), "{shown}");
    assert!(!shown.contains(&format!("npm_aaaa{rest}")), "{shown}");
}

#[tokio::test]
async fn only_the_new_output_comes_back_from_a_full_scrollback() {
    let place = place_with(|settings| {
        settings.shell = "/bin/sh".to_owned();
        settings.scrollback = 6;
    });
    let terminal = terminal_tool();
    let fill = "i=0; while [ $i -lt 20 ]; do echo old-$i; i=$((i+1)); done";
    place
        .call(&terminal, json!({ "op": "run", "command": fill }))
        .await;
    let session = place.terminals().get("default").expect("a terminal");
    assert!(session.snapshot().truncated);
    let run = json!({ "op": "run", "command": "printf 'new\\ntail\\n'" });
    let new = place.call(&terminal, run).await;
    assert!(printed(&new, "new\ntail"), "{new:?}");
    assert!(!new.output.contains("old-"), "{new:?}");
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_command_that_asks_gets_its_answer() {
    let place = place_with(|settings| settings.shell = "/bin/sh".to_owned());
    let terminal = terminal_tool();
    let command = "sh -c 'printf \"name? \"; read name; echo \"hello $name\"; sleep 60'";
    let asked = place
        .call(&terminal, json!({ "op": "run", "command": command }))
        .await;
    assert!(asked.ok, "{asked:?}");
    assert_eq!(data(&asked, "waitingForInput"), &json!(true));
    assert!(asked.output.contains(
        "Waiting for input: the command is blocked reading the terminal. Send input with op \"write\" and id \"default\", or stop it with op \"kill\"."
    ));
    let answered = place
        .call(&terminal, json!({ "op": "write", "input": "flecten\n" }))
        .await;
    assert!(
        answered.output.contains("hello flecten"),
        "{}",
        answered.output
    );
    let read = place.call(&terminal, json!({ "op": "read" })).await;
    assert!(read.output.contains("hello flecten"));
    let killed = place.call(&terminal, json!({ "op": "kill" })).await;
    assert_eq!(killed.output, "Terminal default closed.");
    let again = place.call(&terminal, json!({ "op": "kill" })).await;
    assert_eq!(again.output, "Terminal default was not running.");
    let gone = place.call(&terminal, json!({ "op": "read" })).await;
    assert_eq!(
        gone.error.as_deref(),
        Some("Terminal default is not running")
    );
}

#[tokio::test]
async fn a_slow_command_runs_on_after_the_wait() {
    let place = place();
    let run = json!({ "op": "run", "command": "echo up; sleep 60", "timeoutMs": 400 });
    let slow = place.call(&terminal_tool(), run).await;
    assert!(slow.ok);
    assert_eq!(
        (data(&slow, "timedOut"), data(&slow, "running")),
        (&json!(true), &json!(true))
    );
}

#[tokio::test]
async fn a_shell_that_ended_is_replaced_by_the_next_run() {
    let place = place();
    let terminal = terminal_tool();
    let ended = place
        .call(&terminal, json!({ "op": "run", "command": "exit 4" }))
        .await;
    assert_eq!(
        (data(&ended, "exitCode"), data(&ended, "running")),
        (&json!(4), &json!(false))
    );
    let next = place
        .call(&terminal, json!({ "op": "run", "command": "printf again" }))
        .await;
    assert!(printed(&next, "again"), "{next:?}");
}

#[tokio::test]
async fn an_open_terminal_takes_no_command_under_another_boundary() {
    let mut place = place();
    let terminal = terminal_tool();
    assert!(
        place
            .call(&terminal, json!({ "op": "run", "command": "true" }))
            .await
            .ok
    );
    if !place.confine() {
        return;
    }
    let refused = place
        .call(&terminal, json!({ "op": "run", "command": "touch ran" }))
        .await;
    let error = "Execution boundary changed. Close this terminal and start a new one before sending another command.";
    assert_eq!(refused.error.as_deref(), Some(error));
    assert!(place.call(&terminal, json!({ "op": "read" })).await.ok);
    assert!(place.call(&terminal, json!({ "op": "kill" })).await.ok);
    let confined = place
        .call(&terminal, json!({ "op": "run", "command": "echo in" }))
        .await;
    assert!(confined.ok, "{confined:?}");
    assert!(!place.dir.join("ran").exists());
}

#[tokio::test]
async fn an_aborted_call_ends_the_command_and_its_terminal() {
    let place = place();
    let (terminal, signal) = (terminal_tool(), place.context.signal.clone());
    let command = "sh -c 'echo $$ > pid; sleep 60; true'";
    let run = place.call(&terminal, json!({ "op": "run", "command": command }));
    let stop = async {
        let pid = pid_in(&place.dir.join("pid")).await;
        signal.cancel();
        pid
    };
    let (stopped, pid) = tokio::join!(run, stop);
    assert_eq!(
        stopped.error.as_deref(),
        Some("Terminal default aborted; process tree stopped")
    );
    assert_eq!(data(&stopped, "aborted"), &json!(true));
    until_dead(pid).await;
    until("the terminal to close", || {
        place.terminals().list().is_empty()
    })
    .await;
}

#[tokio::test]
async fn a_terminal_changes_its_size() {
    let place = place();
    let terminal = terminal_tool();
    let run = json!({ "op": "run", "command": "true", "cols": 90, "rows": 20 });
    place.call(&terminal, run).await;
    let resized = place
        .call(&terminal, json!({ "op": "resize", "rows": 30 }))
        .await;
    assert_eq!(resized.output, "Terminal default resized to 90x30.");
    let size = place
        .call(&terminal, json!({ "op": "run", "command": "stty size" }))
        .await;
    assert!(printed(&size, "30 90"), "{size:?}");
}

#[tokio::test]
async fn typed_text_gets_a_checkpoint_and_looking_does_not() {
    let mut place = place();
    let snapshots = Snapshots::default();
    let asked = snapshots.0.clone();
    place.context.shell_checkpoints = Some(Arc::new(snapshots));
    let terminal = terminal_tool();
    let run = place
        .call(&terminal, json!({ "op": "run", "command": "true" }))
        .await;
    assert_eq!(data(&run, "checkpoint")["files"], json!(2));
    assert_eq!(run.notice, None);
    let run = json!({ "op": "run", "command": "sleep 60", "timeoutMs": 300, "id": "slow" });
    let slow = place.call(&terminal, run).await;
    assert!(
        slow.notice
            .expect("a notice")
            .contains("no snapshot covers")
    );
    place.call(&terminal, json!({ "op": "read" })).await;
    let labels: Vec<_> = asked
        .lock()
        .unwrap()
        .iter()
        .map(|step| step.label.clone())
        .collect();
    assert_eq!(labels, ["terminal: true", "terminal: sleep 60"]);
}

#[tokio::test]
async fn an_open_terminal_keeps_its_shell_when_the_setting_changes() {
    let place = place_with(|settings| settings.shell = "/bin/sh".to_owned());
    let terminal = terminal_tool();
    let run = json!({ "op": "run", "command": "KEPT=here; true" });
    assert!(place.call(&terminal, run).await.ok);
    let mut settings = place.terminals().settings();
    settings.shell = "/bin/bash".to_owned();
    place.terminals().configure(settings);
    let run = json!({ "op": "run", "command": "echo \"$KEPT\"" });
    let next = place.call(&terminal, run).await;
    assert!(printed(&next, "here"), "{next:?}");
    assert_eq!(
        place.terminals().get("default").unwrap().shell_path(),
        "/bin/sh"
    );
}
