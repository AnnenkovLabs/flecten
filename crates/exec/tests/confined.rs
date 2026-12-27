use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fl_base::testing::temp_dir;
use fl_base::{Abort, Error};
use fl_exec::{CommandLine, SandboxedRun, detect_sandbox, run_sandboxed};
use fl_ports::OsSandbox;

use crate::support::{confinement, number_after, until_dead};

fn run(script: &str, cwd: &Path, sandbox: OsSandbox) -> SandboxedRun {
    SandboxedRun {
        command: CommandLine::new("/bin/sh", vec!["-c".to_owned(), script.to_owned()]),
        cwd: cwd.to_owned(),
        sandbox,
        environment: [("ADDED".to_owned(), "yes".to_owned())].into(),
        timeout: Duration::from_secs(20),
        limits: None,
        on_output: None,
    }
}

#[tokio::test]
async fn a_confined_command_reports_its_end() {
    let (dir, outside) = (temp_dir(), temp_dir());
    let Some(sandbox) = confinement(&dir) else {
        return;
    };
    let away = outside.join("away");
    let script = format!(
        "echo $ADDED ${{CARGO_MANIFEST_DIR:-hidden}}; echo in > here; echo out > '{}'; exit 5",
        away.display()
    );
    let seen = Arc::new(Mutex::new(String::new()));
    let sink = seen.clone();
    let mut command = run(&script, &dir, sandbox.clone());
    command.on_output = Some(Arc::new(move |text, _| {
        sink.lock().unwrap().push_str(&text);
        // The command goes on without a listener that fails.
        Box::pin(async { Err(Error::invalid("full")) })
    }));
    let done = run_sandboxed(command, &detect_sandbox(), &Abort::new())
        .await
        .unwrap();
    assert_eq!(done.exit_code, Some(5));
    assert!(done.output.starts_with("yes hidden\n"), "{}", done.output);
    assert!(!done.truncated && !done.timed_out && !done.aborted);
    assert!(!seen.lock().unwrap().is_empty());
    assert!(dir.join("here").exists() && !away.exists());
}

#[tokio::test]
async fn a_confined_command_has_its_own_streams_by_name() {
    let dir = temp_dir();
    let Some(sandbox) = confinement(&dir) else {
        return;
    };
    let script = "echo one > /dev/stderr; echo two | cat /dev/stdin; echo three > /dev/fd/1";
    let done = run_sandboxed(run(script, &dir, sandbox), &detect_sandbox(), &Abort::new())
        .await
        .unwrap();
    for word in ["one", "two", "three"] {
        assert!(done.output.contains(word), "{}", done.output);
    }
}

#[tokio::test]
async fn a_time_limit_and_an_abort_have_their_own_codes() {
    let dir = temp_dir();
    let Some(sandbox) = confinement(&dir) else {
        return;
    };
    let mut slow = run("echo started; sleep 60", &dir, sandbox.clone());
    slow.timeout = Duration::from_millis(300);
    let done = run_sandboxed(slow, &detect_sandbox(), &Abort::new())
        .await
        .unwrap();
    assert_eq!((done.exit_code, done.timed_out), (Some(124), true));
    assert_eq!(done.output, "started");

    let abort = Abort::new();
    let stop = abort.clone();
    let mut command = run("echo started; sleep 60", &dir, sandbox);
    command.on_output = Some(Arc::new(move |_, _| {
        stop.cancel();
        Box::pin(async { Ok(()) })
    }));
    let done = run_sandboxed(command, &detect_sandbox(), &abort)
        .await
        .unwrap();
    assert_eq!((done.exit_code, done.aborted), (Some(130), true));
}

#[tokio::test]
async fn a_command_with_everything_open_leaves_no_process() {
    let dir = temp_dir();
    // Any other command has process ids of its own, which mean nothing out here.
    let open = OsSandbox {
        writable_paths: vec!["/".into()],
        ..OsSandbox::default()
    };
    let command = run("setsid sleep 60 & echo CHILD:$!.", &dir, open);
    let done = run_sandboxed(command, &detect_sandbox(), &Abort::new())
        .await
        .unwrap();
    assert_eq!(done.exit_code, Some(0));
    until_dead(number_after(&done.output, "CHILD:").unwrap()).await;
}

#[tokio::test]
async fn output_over_the_limit_keeps_both_ends() {
    let dir = temp_dir();
    let script =
        "echo HEAD_LINE; head -c 3000000 /dev/zero | tr '\\0' x; echo; echo TAIL_ERROR; exit 3";
    if let Some(sandbox) = confinement(&dir) {
        let command = run(script, &dir, sandbox);
        let done = run_sandboxed(command, &detect_sandbox(), &Abort::new())
            .await
            .unwrap();
        assert_eq!((done.exit_code, done.truncated), (Some(3), true));
        let start = &done.output[..done.output.len().min(200)];
        assert!(start.starts_with("HEAD_LINE\nx"), "{start}");
        assert!(done.output.contains("middle output omitted"));
        assert!(done.output.contains("x\nTAIL_ERROR"));
        assert!(
            done.output.len() < 2 * 1024 * 1024 + 100,
            "{}",
            done.output.len()
        );
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_process_that_left_with_the_pipe_does_not_hold_the_result() {
    let dir = temp_dir();
    // Without the variables of the command nothing tells that it belongs to it.
    let command = run(
        "env -i setsid sleep 5 & echo done",
        &dir,
        OsSandbox::default(),
    );
    let started = Instant::now();
    let done = run_sandboxed(command, &detect_sandbox(), &Abort::new())
        .await
        .unwrap();
    assert_eq!((done.exit_code, done.output.trim()), (Some(0), "done"));
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[test]
fn a_confined_command_cannot_read_the_folder_of_the_agent_browser() {
    let root = temp_dir();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "confined::browser_process",
            "--ignored",
            "--nocapture",
        ])
        .env("FLECTEN_PROFILE", root.join("profile"))
        .env("BROWSER_TEST_ROOT", &*root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The process under test, not a test. The second round is the sandbox of Twin, whose workspace
/// lies elsewhere.
#[tokio::test]
#[ignore = "started by the test with a profile of its own"]
async fn browser_process() {
    let Some(root) = std::env::var_os("BROWSER_TEST_ROOT").map(std::path::PathBuf::from) else {
        return;
    };
    let vault = root.join("profile/browser/logins.json");
    std::fs::create_dir_all(vault.parent().unwrap()).unwrap();
    std::fs::write(&vault, "vault-bytes").unwrap();
    std::fs::write(root.join("plain.txt"), "plain-bytes").unwrap();
    let desk = temp_dir();
    let Some(open) = confinement(&root) else {
        return;
    };
    let isolated = OsSandbox {
        workspace_root: desk.to_path_buf(),
        read_only_paths: vec![root.clone()],
        isolated: true,
        ..open.clone()
    };
    for (cwd, sandbox) in [(root.as_path(), open), (&desk, isolated)] {
        let script = format!("cat '{0}/plain.txt' '{1}'", root.display(), vault.display());
        let done =
            run_sandboxed(run(&script, cwd, sandbox), &detect_sandbox(), &Abort::new()).await;
        let output = done.unwrap().output;
        assert!(
            output.contains("plain-bytes") && !output.contains("vault-bytes"),
            "{output}"
        );
    }
}

/// Everything of the computer is there to read, except what opens it or signs in to it.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn closed_places_show_only_what_was_opened() {
    let (dir, away) = (temp_dir(), temp_dir());
    let Some(mut sandbox) = confinement(&dir) else {
        return;
    };
    let secrets = away.join("secrets");
    std::fs::create_dir_all(secrets.join("open")).unwrap();
    std::fs::write(secrets.join("key"), "KEY").unwrap();
    std::fs::write(secrets.join("open/note"), "NOTE").unwrap();
    std::fs::write(away.join("token"), "TOKEN").unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(away.join("control.sock")).unwrap();
    std::fs::create_dir_all(dir.join("apps/api")).unwrap();
    std::fs::write(dir.join("apps/api/.env.staging"), "NESTED").unwrap();
    sandbox.closed_paths = ["secrets", "token", "control.sock"]
        .map(|name| away.join(name))
        .into();
    let script = format!(
        "cd '{}'; cat secrets/key token secrets/open/note '{}/apps/api/.env.staging'; \
         [ -S control.sock ] && echo SOCKET; echo end",
        away.display(),
        dir.display()
    );
    let output = async |sandbox: &OsSandbox| {
        let command = run(&script, &dir, sandbox.clone());
        let done = run_sandboxed(command, &detect_sandbox(), &Abort::new()).await;
        let output = done.unwrap().output;
        // What the errors say can come after it, through another pipe.
        assert!(output.contains("end"), "{output}");
        ["KEY", "TOKEN", "NOTE", "NESTED", "SOCKET"].map(|word| output.contains(word))
    };
    // The temporary folder of the test is itself hidden until a folder of it is opened.
    sandbox.writable_paths = vec![secrets.join("open")];
    let only_the_note = [false, false, true, false, false];
    assert_eq!(output(&sandbox).await, only_the_note);
    // Opening the folder around them shows no closed place but the socket.
    sandbox.writable_paths = vec![away.to_path_buf()];
    assert_eq!(output(&sandbox).await, [false, false, false, false, true]);
    sandbox.writable_paths = vec![secrets.clone()];
    assert_eq!(output(&sandbox).await, [true, false, true, false, false]);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_confined_command_cannot_stop_the_programs_of_the_person() {
    let dir = temp_dir();
    let Some(sandbox) = confinement(&dir) else {
        return;
    };
    let mut program = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let script = format!("kill -9 {} || echo NOBODY", program.id());
    let done = run_sandboxed(
        run(&script, &dir, sandbox),
        &detect_sandbox(),
        &Abort::new(),
    )
    .await;
    let left = program.try_wait().unwrap();
    program.kill().unwrap();
    program.wait().unwrap();
    assert!(done.unwrap().output.contains("NOBODY") && left.is_none());
}
