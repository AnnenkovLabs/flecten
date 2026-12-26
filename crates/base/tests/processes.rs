#![cfg(unix)]

use std::process::Stdio;
use std::time::Duration;

use fl_base::git::{GitCall, GitOutput, git_base_environment, run_git};
use fl_base::process::{Liveness, end_process, feed, liveness, start_time};
use fl_base::testing::temp_dir;
use tokio::process::Command;
use tokio::time::Instant;

/// A shell stands in for git: it ends, fails and hangs on demand.
async fn shell(script: &str, call: GitCall) -> GitOutput {
    let dir = temp_dir();
    let environment = git_base_environment();
    run_git("sh".as_ref(), &["-c", script], &dir, &environment, call)
        .await
        .unwrap()
}

fn within(ms: u64) -> Option<Instant> {
    Some(Instant::now() + Duration::from_millis(ms))
}

#[tokio::test]
async fn git_returns_output_and_exit_code() {
    let input = vec![b'x'; 300_000];
    let call = GitCall {
        input: Some(input.clone()),
        ..GitCall::default()
    };
    let output = shell("cat; echo problem >&2; exit 3", call).await;
    assert_eq!(
        (output.code, output.stdout == input, output.stderr.as_str()),
        (3, true, "problem\n")
    );
    // A process that does not read its input is no failure.
    let call = GitCall {
        input: Some(input),
        ..GitCall::default()
    };
    assert_eq!(shell("echo done", call).await.text(), "done\n");
    assert_eq!(
        shell("echo $GITHUB_TOKEN$LC_ALL", GitCall::default())
            .await
            .text(),
        "C\n"
    );
}

#[tokio::test]
async fn git_stops_at_its_limits() {
    let started = Instant::now();
    let output = shell(
        "echo a; exec sleep 20",
        GitCall {
            deadline: within(200),
            ..GitCall::default()
        },
    )
    .await;
    assert_eq!(
        (output.code, output.timed_out, output.text().as_str()),
        (137, true, "a\n")
    );
    let output = shell(
        "exec yes",
        GitCall {
            max_output: Some(100_001),
            ..GitCall::default()
        },
    )
    .await;
    assert_eq!(
        (output.stdout.len(), output.truncated, output.timed_out),
        (100_001, true, false)
    );
    let output = shell(
        "echo never",
        GitCall {
            deadline: within(0),
            ..GitCall::default()
        },
    )
    .await;
    assert_eq!(
        (output.code, output.timed_out, output.stdout.len()),
        (124, true, 0)
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[tokio::test]
async fn a_process_left_by_a_hook_does_not_hold_git() {
    let started = Instant::now();
    let output = shell("sleep 5 & echo done", GitCall::default()).await;
    assert_eq!((output.code, output.text().as_str()), (0, "done\n"));
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[tokio::test]
async fn a_missing_git_is_an_error() {
    let dir = temp_dir();
    let environment = git_base_environment();
    let result = run_git(
        "no-such-git".as_ref(),
        &[],
        &dir,
        &environment,
        GitCall::default(),
    )
    .await;
    assert_eq!(result.unwrap_err().code, fl_base::codes::NOT_FOUND);
}

#[tokio::test]
async fn a_process_ends_even_when_it_ignores_the_request() {
    let start = |script: &str| {
        let mut command = Command::new("sh");
        command
            .args(["-c", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        command.spawn().unwrap()
    };
    let mut polite = start("exec sleep 30");
    let pid = polite.id().unwrap();
    let started = start_time(pid);
    assert_eq!(liveness(pid, started.as_deref()), Liveness::Alive);
    if cfg!(target_os = "linux") {
        assert_eq!(liveness(pid, Some("1")), Liveness::Dead);
    }
    let clock = Instant::now();
    end_process(&mut polite).await;
    assert!(clock.elapsed() < Duration::from_millis(1500));
    assert_eq!(liveness(pid, None), Liveness::Dead);

    let mut stubborn = start("trap '' TERM; echo ready; while :; do sleep 0.1; done");
    let mut ready = [0; 6];
    tokio::io::AsyncReadExt::read_exact(stubborn.stdout.as_mut().unwrap(), &mut ready)
        .await
        .unwrap();
    end_process(&mut stubborn).await;
    assert!(stubborn.try_wait().unwrap().is_some());

    let mut deaf = start("exit 0");
    feed(deaf.stdin.take().unwrap(), vec![0; 1_000_000]).await;
    assert!(deaf.wait().await.unwrap().success());
}
