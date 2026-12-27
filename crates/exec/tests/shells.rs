use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use fl_base::Abort;
use fl_base::testing::temp_dir;
use fl_exec::{CommandRun, run_command, shell_command};
use fl_ports::{JobOptions, OutputChannel, TerminalStart, Terminals};

use crate::support::{manager, until};

fn at(cwd: &Path) -> JobOptions {
    JobOptions {
        cwd: cwd.to_owned(),
        ..JobOptions::default()
    }
}

#[tokio::test]
async fn fish_asks_a_terminal_of_the_agent_nothing() {
    let Some(fish) = fl_base::env::which("fish") else {
        eprintln!("skipped: fish is not installed");
        return;
    };
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let start = TerminalStart {
        cwd: dir.to_path_buf(),
        shell: Some(fish.to_string_lossy().into_owned()),
        env: [("HOME".to_owned(), dir.to_string_lossy().into_owned())].into(),
        ..TerminalStart::default()
    };
    let session = manager.create("main", start).unwrap();
    session.write("math 6 x 7\r").unwrap();
    until("the answer", || {
        session.snapshot().plain_text.contains("\n42")
    })
    .await;
    let output = session.snapshot().output;
    assert!(!output.contains("\x1b[0c"), "{output:?}");
    manager.close_all().await;
}

#[tokio::test]
async fn a_byte_order_mark_of_the_shell_is_not_output() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let job = manager.start_job(r"printf '\357\273\277ok'", at(&dir), None);
    assert_eq!(job.wait(None).await.job.log, "ok");
}

#[cfg(unix)]
#[tokio::test]
async fn a_command_is_alone_with_its_output_and_does_not_find_itself() {
    let home = temp_dir();
    for profile in [".bash_profile", ".zprofile"] {
        std::fs::write(home.join(profile), "echo greeting; export FROM_PROFILE=1\n").unwrap();
    }
    let script = "echo \"$FROM_PROFILE $#\"; env | grep -c FLECTEN_COMMAND; \
                  pgrep -f needle-in-no-program; echo end >&2; (exit 7)";
    for shell in ["bash", "zsh"] {
        let Some(shell) = fl_base::env::which(shell) else {
            continue;
        };
        let mut environment: std::collections::BTreeMap<_, _> = std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value)))
            .collect();
        environment.insert("HOME".to_owned(), home.to_path_buf().into());
        let run = CommandRun {
            command: shell_command(&shell.to_string_lossy(), script),
            cwd: home.to_path_buf(),
            environment,
            timeout: Duration::from_secs(20),
            limits: None,
            on_output: None,
        };
        let done = run_command(run, &Abort::new()).await.unwrap();
        assert_eq!(done.output.text(""), "1 0\n0\nend\n", "{shell:?}");
        assert_eq!(done.exit.code, Some(7));
    }
}

const ERROR_FIRST: &str = "echo error >&2; echo line";

#[tokio::test(flavor = "multi_thread")]
async fn an_error_message_keeps_its_place_in_the_log_of_a_job() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    // Two readers that race get it wrong every third time.
    for _ in 0..30 {
        let job = manager.start_job(ERROR_FIRST, at(&dir), None);
        assert_eq!(job.wait(None).await.job.log, "error\nline\n");
    }
}

#[tokio::test]
async fn a_slow_receiver_does_not_change_the_order_of_the_output() {
    let dir = temp_dir();
    let run = CommandRun {
        command: shell_command("/bin/sh", ERROR_FIRST),
        cwd: dir.to_path_buf(),
        environment: std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value)))
            .collect(),
        timeout: Duration::from_secs(20),
        limits: None,
        on_output: Some(Arc::new(|_, channel| {
            Box::pin(async move {
                if channel == OutputChannel::Stderr {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Ok(())
            })
        })),
    };
    let done = run_command(run, &Abort::new()).await.unwrap();
    assert_eq!(done.output.text(""), "error\nline\n");
}
