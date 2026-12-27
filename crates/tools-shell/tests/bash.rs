use std::sync::Arc;

use fl_policy::Protection;
use fl_ports::{PROTECTED_OUTPUT_TRUNCATED, TerminalLimits, TerminalPorts};
use fl_tools_shell::bash_tool;
use serde_json::{Value, json};

use crate::support::{Card, Snapshots, data, pid_in, place, place_with, until_dead};

#[tokio::test]
async fn a_command_tells_its_output_and_how_it_ended() {
    let place = place();
    let done = place
        .call(&bash_tool(), json!({ "command": "printf hi" }))
        .await;
    assert!(done.ok);
    assert_eq!(done.output, "hi");
    let mut told = done.data.clone().expect("data");
    assert!(told["durationMs"].is_u64());
    told["durationMs"] = json!(0);
    let expected = json!({
        "kind": "terminal", "command": "printf hi", "exitCode": 0, "output": "hi",
        "truncated": false, "timedOut": false, "aborted": false, "sandboxed": false,
        "durationMs": 0,
    });
    assert_eq!(told.to_string(), expected.to_string());
    let log = done.full_output_path.expect("a log");
    assert_eq!(std::fs::read_to_string(log).unwrap(), "hi");

    let failed = place
        .call(&bash_tool(), json!({ "command": "echo no; exit 3" }))
        .await;
    assert!(!failed.ok);
    assert!(
        failed
            .error
            .unwrap()
            .starts_with("Command exited with code 3 after ")
    );
    assert!(failed.trailer.unwrap().starts_with("[exit 3, "));
}

#[tokio::test]
async fn a_failed_run_shows_progress_lines_once_and_folds_passing_tests() {
    let command = "printf 'Step 10%%\\rStep 100%%\\n(pass) t1\\n(pass) t2\\n(pass) t3\\n(pass) t4\\n(pass) t5\\n(pass) t6\\n(fail) t7\\nError: boom\\n'; exit 1";
    let failed = place()
        .call(&bash_tool(), json!({ "command": command }))
        .await;
    assert_eq!(
        failed.output.trim_end(),
        "Step 100%\n... [6 passing test lines omitted] ...\n(fail) t7\nError: boom"
    );
}

#[tokio::test]
async fn commands_run_in_the_shell_and_folder_that_were_chosen() {
    let place = place_with(|settings| settings.shell = "/bin/sh".to_owned());
    std::fs::create_dir(place.dir.join("sub")).unwrap();
    std::fs::write(place.dir.join("file"), "").unwrap();
    let bash = bash_tool();
    let command = "printf '%s %s' \"$0\" \"$PWD\"";
    let done = place
        .call(&bash, json!({ "command": command, "cwd": "sub" }))
        .await;
    assert_eq!(done.output, format!("/bin/sh {}/sub", place.dir.display()));
    let missing = place
        .call(&bash, json!({ "command": "ls", "cwd": "gone" }))
        .await;
    assert_eq!(
        missing.error.as_deref(),
        Some("Working directory not found: gone")
    );
    let file = place
        .call(&bash, json!({ "command": "ls", "cwd": "file" }))
        .await;
    assert_eq!(file.error.as_deref(), Some("Not a directory: file"));
}

#[tokio::test]
async fn programs_neither_page_nor_draw_and_the_session_has_the_last_word() {
    let mut place = place();
    // The host can name a terminal that draws; the commands still get a plain one.
    place.allow(&["PATH", "TERM"]);
    let command = "printf '%s|%s|%s|%s|%s|%s|%s' \"$NO_COLOR\" \"$GIT_TERMINAL_PROMPT\" \"$GIT_PAGER\" \"$PAGER\" \"$TERM\" \"$OWN\" \"$HOME\"";
    let bash = bash_tool();
    let plain = place.call(&bash, json!({ "command": command })).await;
    assert_eq!(plain.output, "1|0|cat|cat|dumb||");
    let own = [("OWN", "yes"), ("PAGER", "less")];
    let own = own.map(|(name, value)| (name.to_owned(), value.to_owned()));
    place.context.env = Arc::new(own.into());
    let changed = place.call(&bash, json!({ "command": command })).await;
    assert_eq!(changed.output, "1|0|cat|less|dumb|yes|");
}

#[tokio::test]
async fn a_command_that_takes_too_long_ends_with_its_children() {
    let place = place();
    let command = "sleep 60 & echo $! > child; echo started; wait";
    let late = place
        .call(
            &bash_tool(),
            json!({ "command": command, "timeoutMs": 700 }),
        )
        .await;
    assert_eq!(late.error.as_deref(), Some("Command timed out after 700ms"));
    assert_eq!(
        (data(&late, "timedOut"), data(&late, "exitCode")),
        (&json!(true), &json!(124))
    );
    assert_eq!(late.output.trim_end(), "started");
    until_dead(pid_in(&place.dir.join("child")).await).await;
}

#[tokio::test]
async fn an_aborted_call_starts_nothing_more() {
    let place = place();
    let (bash, signal) = (bash_tool(), place.context.signal.clone());
    let running = place.call(&bash, json!({ "command": "echo $$ > pid; sleep 60" }));
    let stop = async {
        let pid = pid_in(&place.dir.join("pid")).await;
        signal.cancel();
        pid
    };
    let (stopped, pid) = tokio::join!(running, stop);
    assert!(stopped.error.unwrap().starts_with("Command aborted after "));
    until_dead(pid).await;
    let refused = place.call(&bash, json!({ "command": "touch ran" })).await;
    assert_eq!(
        (data(&refused, "aborted"), data(&refused, "exitCode")),
        (&json!(true), &json!(130))
    );
    assert!(!place.dir.join("ran").exists());
}

#[tokio::test]
async fn the_confinement_holds_and_is_told() {
    let mut place = place();
    if !place.confine() {
        return;
    }
    let outside = fl_base::testing::temp_dir();
    let command = format!(
        "echo kept > own; echo lost > '{}/file'; cat own",
        outside.display()
    );
    let done = place
        .call(&bash_tool(), json!({ "command": command }))
        .await;
    assert_eq!(data(&done, "sandboxed"), &json!(true));
    assert!(done.output.ends_with("kept"), "{}", done.output);
    assert!(!outside.join("file").exists());

    // Nothing can be mounted on a file that is not there, so making it is told instead.
    let command = "echo '{}' > .mcp.json";
    let done = place
        .call(&bash_tool(), json!({ "command": command }))
        .await;
    // The sandbox of macOS knows the path itself and refuses it.
    let told = if cfg!(target_os = "macos") {
        "Operation not permitted"
    } else {
        "there now: .mcp.json."
    };
    assert!(done.output.contains(told), "{}", done.output);
    assert_eq!(
        place.dir.join(".mcp.json").exists(),
        !cfg!(target_os = "macos")
    );
}

#[tokio::test]
async fn a_secret_stays_out_of_the_log_the_card_and_the_result() {
    let mut place = place();
    let card = Arc::new(Card::default());
    place.context.progress = Some(card.clone());
    place.context.provider_protection = Some(Arc::new(Protection::new(&Value::Null)));
    let token = format!("npm_{}", "a".repeat(36));
    let command = format!("printf npm_aaaa; sleep 0.1; printf '%s\\n' {}", &token[8..]);
    let done = place
        .call(&bash_tool(), json!({ "command": command }))
        .await;
    let log = std::fs::read_to_string(done.full_output_path.as_ref().unwrap()).unwrap();
    let shown = card.0.lock().unwrap().clone();
    for text in [&log, &shown, &done.output] {
        assert!(
            text.contains("[[secret_") && !text.contains(&token),
            "{text}"
        );
    }
}

#[tokio::test]
async fn a_long_output_is_whole_on_disk_and_bounded_in_the_result() {
    let mut place = place();
    place.context.secrets = Arc::new(vec!["opaque credential across words".to_owned()]);
    let command = "head -c 4000000 /dev/zero | tr '\\0' x; printf '\\nTOKEN=arbitrary-secret-value\\nopaque credential across words\\nTAIL-привіт\\n'";
    let bash = bash_tool();
    let done = place.call(&bash, json!({ "command": command })).await;
    assert!(done.ok, "{:?}", done.error);
    let log = std::fs::read_to_string(done.full_output_path.unwrap()).unwrap();
    assert!(log.len() > 4_000_000 && log.ends_with("TAIL-привіт\n"));
    assert!(!log.contains("arbitrary-secret-value") && !log.contains("opaque credential"));
    assert!(
        done.output.len() <= 2 * 1024 * 1024 + 100,
        "{}",
        done.output.len()
    );

    // A long output of a protected session is shown to nobody.
    place.context.provider_protection = Some(Arc::new(Protection::new(&Value::Null)));
    let hidden = place.call(&bash, json!({ "command": command })).await;
    assert_eq!(hidden.output, PROTECTED_OUTPUT_TRUNCATED);
    let log = std::fs::read_to_string(hidden.full_output_path.unwrap()).unwrap();
    assert_eq!(log, PROTECTED_OUTPUT_TRUNCATED);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_command_past_a_limit_is_ended_and_says_which_one() {
    let limits = |max_processes, ports| TerminalLimits {
        max_processes,
        max_memory_bytes: 0,
        ports,
    };
    let listen = "python3 -c 'import socket, time; s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind((\"127.0.0.1\", 0)); time.sleep(30)'";
    for (limits, command, reason) in [
        (
            limits(2, None),
            "sleep 30 & sleep 30 & wait",
            "process count",
        ),
        (
            limits(0, Some(TerminalPorts { min: 1, max: 1 })),
            listen,
            "outside 1-1",
        ),
    ] {
        let place = place_with(|settings| settings.limits = limits);
        let ended = place
            .call(&bash_tool(), json!({ "command": command }))
            .await;
        let error = ended.error.clone().expect("an error");
        assert!(error.contains(reason), "{error}");
        assert_eq!(data(&ended, "timedOut"), &json!(false));
        assert_eq!(data(&ended, "resourceError"), &json!(error));
    }
}

#[tokio::test]
async fn expected_outputs_are_checked_after_a_success() {
    let place = place();
    let bash = bash_tool();
    let missing = json!({ "command": "echo done", "expectedOutputs": [{ "path": "a.tar" }] });
    let missing = place.call(&bash, missing).await;
    assert!(!missing.ok);
    let verification = data(&missing, "outputVerification");
    assert_eq!(
        (data(&missing, "exitCode"), verification),
        (&json!(0), &json!("failed"))
    );
    let digest = fl_base::hash::sha256_hex(b"archive\n");
    let made = json!({
        "command": "echo archive > a.tar",
        "expectedOutputs": [{ "path": "a.tar", "minBytes": 7, "sha256": digest }],
    });
    let made = place.call(&bash, made).await;
    assert!(made.ok, "{:?}", made.error);
    assert_eq!(
        data(&made, "verifiedOutputs")[0]["path"],
        json!(place.dir.join("a.tar"))
    );
    assert_eq!(data(&made, "verifiedOutputs")[0]["bytes"], json!(8));
}

#[tokio::test]
async fn a_shell_step_stands_between_two_snapshots() {
    let mut place = place();
    let snapshots = Snapshots::default();
    let asked = snapshots.0.clone();
    place.context.shell_checkpoints = Some(Arc::new(snapshots));
    let done = place
        .call(&bash_tool(), json!({ "command": "rm -rf build\necho" }))
        .await;
    assert_eq!(data(&done, "checkpoint")["id"], json!("cp-1"));
    let asked = asked.lock().unwrap().remove(0);
    assert_eq!(
        (asked.tool.as_str(), asked.label.as_str()),
        ("bash", "bash: rm -rf build")
    );
    assert_eq!(asked.include, ["build"]);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_process_that_left_its_session_ends_with_the_command() {
    let place = place();
    let command = "setsid sleep 60 </dev/null >/dev/null 2>&1 & echo $! > child; exit 0";
    let done = place
        .call(&bash_tool(), json!({ "command": command }))
        .await;
    assert!(done.ok, "{done:?}");
    until_dead(pid_in(&place.dir.join("child")).await).await;
}
