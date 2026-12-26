//! Work of `bash` that goes on after a call.

use std::sync::Arc;
use std::time::Duration;

use fl_ports::ShellRun;
use fl_tools_shell::{bash_shell, bash_tool};
use serde_json::json;

use crate::support::{Card, call, place, until};

#[tokio::test]
async fn a_background_job_is_followed_with_the_same_tool() {
    let place = place();
    let bash = bash_tool();
    let args = json!({ "command": "echo job > \"$TMPDIR/file\"; echo hello", "background": true });
    let started = place.call(&bash, args).await;
    assert!(
        started
            .output
            .starts_with("Started background job job-1 (pid ")
    );
    let waited = place
        .call(&bash, json!({ "op": "wait", "id": "job-1" }))
        .await;
    assert!(waited.ok && waited.output.contains("(finished)") && waited.output.ends_with("hello"));
    assert_eq!(
        std::fs::read_to_string(place.dir.join("scratch/file")).unwrap(),
        "job\n"
    );
    let read = place
        .call(&bash, json!({ "op": "read", "id": "job-1" }))
        .await;
    assert!(
        read.output.ends_with("next offset: 6\n\nhello"),
        "{}",
        read.output
    );
    let listed = place.call(&bash, json!({ "op": "list" })).await;
    assert!(
        listed.output.starts_with("Background jobs:\njob-1 exited"),
        "{}",
        listed.output
    );
    let gone = place
        .call(&bash, json!({ "op": "stop", "id": "job-9" }))
        .await;
    let expected = "Job job-9 not found. Use op=list to see job ids.";
    assert_eq!(gone.error.as_deref(), Some(expected));
}

#[tokio::test]
async fn an_interactive_command_goes_to_a_terminal() {
    let place = place();
    let bash = bash_tool();
    let none = place.call(&bash, json!({ "op": "list" })).await;
    assert_eq!(none.output, "No active background jobs or terminals.");
    let run = json!({ "command": "printf typed", "interactive": true, "id": "side" });
    let run = place.call(&bash, run).await;
    assert!(run.ok && run.output.contains("typed"), "{run:?}");
    let listed = place.call(&bash, json!({ "op": "list" })).await;
    assert!(
        listed
            .output
            .starts_with("Interactive terminals:\nside: running ")
    );
    let closed = place
        .call(&bash, json!({ "op": "kill", "id": "side" }))
        .await;
    assert_eq!(closed.output, "Terminal side closed.");
}

#[tokio::test]
async fn a_feature_of_the_app_follows_its_own_job() {
    let place = place();
    let shown = Arc::new(Card::default());
    let card = shown.clone();
    let run = ShellRun {
        command: "echo noise >&2; sleep 0.2; echo from-the-app; sleep 60".to_owned(),
        background: true,
        persistent: true,
        on_output: Some(Arc::new(move |text: &str| {
            card.0.lock().unwrap().push_str(text)
        })),
        cwd: None,
        timeout: None,
    };
    let started = bash_shell().run(run, place.context.clone()).await.unwrap();
    assert!(started.ok, "{started:?}");
    until("the output", || {
        shown.0.lock().unwrap().contains("from-the-app")
    })
    .await;
    // A monitor is woken by what a command prints, not by its complaints.
    assert!(!shown.0.lock().unwrap().contains("noise"));
    let job = place.terminals().get_job("job-1").expect("a job");
    assert!(job.snapshot().persistent);
    job.stop().await;

    let run = ShellRun {
        command: "sleep 60".to_owned(),
        background: false,
        persistent: false,
        on_output: None,
        cwd: None,
        timeout: Some(Duration::from_millis(50)),
    };
    let late = bash_shell().run(run, place.context.clone()).await.unwrap();
    assert_eq!(late.error.as_deref(), Some("Command timed out after 50ms"));
}

#[tokio::test]
async fn a_session_without_terminals_still_runs_commands() {
    let mut place = place();
    place.context.terminals = None;
    let bash = bash_tool();
    assert!(
        call(&bash, json!({ "command": "true" }), &place.context)
            .await
            .ok
    );
    let job = json!({ "command": "true", "background": true });
    let job = call(&bash, job, &place.context).await;
    assert_eq!(
        job.error.as_deref(),
        Some("Background jobs are not available")
    );
}
