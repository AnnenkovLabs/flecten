use std::sync::{Arc, Mutex};

use fl_policy::Protection;
use fl_ports::TerminalsEvent;
use fl_tools_shell::{bash_tool, jobs_tool};
use serde_json::{Value, json};

use crate::support::{data, place, place_with};

#[tokio::test]
async fn a_failed_job_fails_the_wait_and_a_slow_one_does_not() {
    let place = place();
    let jobs = jobs_tool();
    let empty = place.call(&jobs, json!({ "op": "list" })).await;
    assert_eq!(empty.output, "No background jobs.");
    assert_eq!(
        empty.data.unwrap(),
        json!({ "kind": "jobs", "jobs": [], "remoteJobs": [] })
    );
    let start = |command: &str| {
        let args = json!({ "command": command, "background": true });
        let (place, bash) = (&place, bash_tool());
        async move { place.call(&bash, args).await }
    };
    start("echo no; exit 4").await;
    let failed = place
        .call(&jobs, json!({ "op": "wait", "id": "job-1" }))
        .await;
    assert!(!failed.ok);
    assert_eq!(data(&failed, "job")["exitCode"], json!(4));

    start("echo up; sleep 60").await;
    let args = json!({ "op": "wait", "id": "job-2", "timeoutMs": 200 });
    let slow = place.call(&jobs, args).await;
    assert!(slow.ok && slow.output.contains("(still running after the wait)"));
    assert_eq!(data(&slow, "waitTimedOut"), &json!(true));
    let status = place
        .call(&jobs, json!({ "op": "status", "id": "job-2" }))
        .await;
    assert!(
        status.output.starts_with("job-2 running"),
        "{}",
        status.output
    );
    let stopped = place
        .call(&jobs, json!({ "op": "stop", "id": "job-2" }))
        .await;
    assert_ne!(data(&stopped, "job")["status"], json!("running"));
    assert!(stopped.output.ends_with("up"));
}

#[tokio::test]
async fn an_aborted_wait_leaves_the_job_alone() {
    let place = place();
    let job = json!({ "command": "sleep 60", "background": true });
    place.call(&bash_tool(), job).await;
    let jobs = jobs_tool();
    let wait = place.call(&jobs, json!({ "op": "wait", "id": "job-1" }));
    let abort = async { place.context.signal.cancel() };
    let (waited, ()) = tokio::join!(wait, abort);
    assert_eq!(
        waited.error.as_deref(),
        Some("Wait aborted; the job keeps running")
    );
    let job = place.terminals().get_job("job-1").expect("a job");
    assert!(job.snapshot().finished_at.is_none());
    job.stop().await;
}

#[tokio::test]
async fn a_background_command_never_tells_a_secret() {
    let mut place = place();
    place.context.provider_protection = Some(Arc::new(Protection::new(&Value::Null)));
    let events = Arc::<Mutex<Vec<String>>>::default();
    let heard = events.clone();
    let _listening = place.terminals().on_event(Arc::new(move |event| {
        if let TerminalsEvent::JobStarted { job } | TerminalsEvent::JobCompleted { job, .. } = event
        {
            heard
                .lock()
                .unwrap()
                .push(serde_json::to_string(job).unwrap());
        }
    }));
    let secret = "xoxb-1234567890123456-abcdefghijk";
    let args = json!({ "command": format!("echo {secret}"), "background": true });
    let started = place.call(&bash_tool(), args).await;
    assert!(started.ok, "{:?}", started.error);
    let wait = json!({ "op": "wait", "id": "job-1" });
    let done = place.call(&jobs_tool(), wait).await;
    assert!(done.output.contains("[[secret_"), "{}", done.output);
    let file = started
        .full_output_path
        .expect("a file with the whole output");
    let written = std::fs::read_to_string(file).unwrap();
    assert!(written.contains("[[secret_"), "{written}");
    assert!(!written.contains(secret));
    let events = events.lock().unwrap().join("\n");
    assert!(
        events.contains("[[secret_") && !events.contains(secret),
        "{events}"
    );
}

#[tokio::test]
async fn the_whole_output_of_a_long_job_is_in_a_file() {
    let place = place_with(|settings| settings.max_log_bytes = 64);
    let args = json!({ "command": "seq 1 200", "background": true });
    let started = place.call(&bash_tool(), args).await;
    let wait = json!({ "op": "wait", "id": "job-1" });
    let done = place.call(&jobs_tool(), wait).await;
    let file = started.full_output_path.expect("a file");
    assert!(
        done.output.ends_with(&format!("Whole output: {file}")),
        "{}",
        done.output
    );
    let written = std::fs::read_to_string(file).unwrap();
    assert!(written.starts_with("1\n2\n") && written.ends_with("199\n200\n"));
}
