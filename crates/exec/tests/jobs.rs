use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::temp_dir;
use fl_events::job::JobStatus;
use fl_ports::{Job, JobOptions, TerminalLimits, TerminalPorts, Terminals};

use crate::support::{alive, confinement, manager, number_after, record, until, until_dead};

pub fn at(cwd: &Path) -> JobOptions {
    JobOptions {
        cwd: cwd.to_owned(),
        ..JobOptions::default()
    }
}

async fn number_in_log(job: &Arc<dyn Job>, label: &str) -> u32 {
    let mut found = None;
    until(label, || {
        found = number_after(&job.snapshot().log, label);
        found.is_some()
    })
    .await;
    found.unwrap()
}

#[tokio::test]
async fn a_job_reports_its_output_and_how_it_ended() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let events = record(&manager);
    let streamed = Arc::new(Mutex::new(String::new()));
    let sink = streamed.clone();
    let options = JobOptions {
        on_output: Some(Arc::new(move |text| sink.lock().unwrap().push_str(text))),
        env: [("GREETING".to_owned(), "a b".to_owned())].into(),
        ..at(&dir)
    };
    let job = manager.start_job(
        "echo \"$GREETING\"; sleep 0.05; echo TWO; pwd",
        options,
        None,
    );
    let done = job.wait(None).await;
    assert!(!done.timed_out);
    assert_eq!(done.job.status, JobStatus::Exited);
    assert_eq!(done.job.exit_code, Some(0));
    assert_eq!(done.job.log, format!("a b\nTWO\n{}\n", dir.display()));
    assert_eq!(done.job.log_bytes, done.job.log.len() as u64);
    assert!(done.job.finished_at >= Some(done.job.started_at));
    assert_eq!(*streamed.lock().unwrap(), done.job.log);

    let failed = manager.start_job("echo BAD >&2; exit 7", at(&dir), None);
    let done = failed.wait(None).await;
    assert_eq!(done.job.status, JobStatus::Failed);
    assert_eq!(done.job.exit_code, Some(7));
    assert!(done.job.error.unwrap().contains("code 7"));
    assert_eq!(done.job.log, "BAD\n");

    manager.settled_job("job-1").await;
    manager.settled_job("job-2").await;
    let mut events = events.lock().unwrap().clone();
    events.sort();
    let expected = [
        "completed job-1 true 0",
        "completed job-2 true 0",
        "started job-1",
        "started job-2",
    ];
    assert_eq!(events, expected);
    assert_eq!(manager.list_jobs().len(), 2);
    assert!(manager.get_job("job-2").is_some() && manager.get_job("job-3").is_none());
}

#[tokio::test]
async fn a_wait_that_runs_out_leaves_the_job_and_a_stop_ends_its_tree() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    // The second child leaves the process group, as a daemon does.
    let command = "sleep 60 & echo CHILD:$!.; \
        perl -MPOSIX=setsid -e 'setsid; exec @ARGV' sh -c 'echo AWAY:$$.; exec sleep 60' & wait";
    let job = manager.start_job(command, at(&dir), None);
    let child = number_in_log(&job, "CHILD:").await;
    let away = number_in_log(&job, "AWAY:").await;
    assert!(alive(child) && alive(away));

    let short = job.wait(Some(Duration::from_millis(50))).await;
    assert!(short.timed_out);
    assert_eq!(short.job.status, JobStatus::Running);

    let stopped = job.stop().await;
    assert_eq!(stopped.status, JobStatus::Stopped);
    for pid in [stopped.pid.unwrap(), child, away] {
        until_dead(pid).await;
    }
}

#[tokio::test]
async fn a_time_limit_ends_the_job() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    let options = JobOptions {
        timeout: Some(Some(Duration::from_millis(150))),
        ..at(&dir)
    };
    let done = manager
        .start_job("echo first; sleep 60", options, None)
        .wait(None)
        .await
        .job;
    assert!(done.timed_out);
    assert_ne!(done.status, JobStatus::Running);
    assert_eq!(done.log, "first\n");
    until_dead(done.pid.unwrap()).await;
}

#[tokio::test]
async fn a_job_ends_when_an_orphan_keeps_its_output_open() {
    let (dir, manager) = (temp_dir(), manager(|_| {}));
    // Without the variable of the job the orphan cannot be found any more.
    let command = "env -i /usr/bin/setsid /bin/sleep 5 & echo ORPHAN:$!.; echo done";
    let started = std::time::Instant::now();
    let done = manager
        .start_job(command, at(&dir), None)
        .wait(None)
        .await
        .job;
    assert_eq!(done.status, JobStatus::Exited);
    assert!(done.log.contains("done\n"));
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[tokio::test]
async fn a_broken_limit_fails_the_job() {
    let limits = |max_processes, max_memory_bytes| TerminalLimits {
        max_processes,
        max_memory_bytes,
        ports: Some(TerminalPorts { min: 1, max: 2 }),
    };
    let dir = temp_dir();
    let many = manager(|settings| settings.limits = limits(6, 1 << 30));
    let command = "for i in 1 2 3 4 5 6 7 8 9; do sleep 60 & done; wait";
    let done = many.start_job(command, at(&dir), None).wait(None).await.job;
    assert_eq!(done.status, JobStatus::Failed);
    assert!(done.error.unwrap().contains("process count"));

    let small = manager(|settings| settings.limits = limits(64, 48 << 20));
    let command = "text=$(head -c 90000000 /dev/zero | tr '\\0' x); sleep 60";
    let done = small
        .start_job(command, at(&dir), None)
        .wait(None)
        .await
        .job;
    assert_eq!(done.status, JobStatus::Failed);
    assert!(done.error.unwrap().contains("memory"));
}

#[tokio::test]
async fn the_end_of_a_session_leaves_persistent_jobs() {
    let dir = temp_dir();
    let manager = manager(|_| {});
    let options = JobOptions {
        persistent: true,
        ..at(&dir)
    };
    let kept = manager.start_job("sleep 60", options, None);
    let ended = manager.start_job("sleep 60", at(&dir), None);
    let settled = manager.settled_job("job-1");
    manager.close_all().await;
    assert_eq!(ended.snapshot().status, JobStatus::Stopped);
    until_dead(ended.snapshot().pid.unwrap()).await;
    assert_eq!(kept.snapshot().status, JobStatus::Running);
    assert!(manager.list_jobs().is_empty());

    let pid = kept.stop().await.pid.unwrap();
    until_dead(pid).await;
    // Nobody waits for ever for a job that has left.
    tokio::time::timeout(Duration::from_secs(5), settled)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_job_that_cannot_start_is_told_in_order() {
    let manager = manager(|settings| settings.shell = "flecten-missing-shell".to_owned());
    let events = record(&manager);
    let finalize = |_| -> fl_base::BoxFuture<'static, _> {
        Box::pin(async { Some([("changes".to_owned(), 1.into())].into_iter().collect()) })
    };
    let dir = temp_dir();
    let job = manager.start_job("echo ok", at(&dir), Some(Box::new(finalize)));
    let done = job.wait(None).await.job;
    assert_eq!(done.status, JobStatus::Failed);
    assert!(done.error.unwrap().contains("flecten-missing-shell"));
    manager.settled_job(&done.id).await;
    let expected = ["started job-1", "completed job-1 true 1"];
    assert_eq!(*events.lock().unwrap(), expected);
}

#[tokio::test]
async fn a_failing_finalizer_does_not_hide_the_end() {
    let (dir, manager) = (
        temp_dir(),
        manager(|settings| settings.notifications = false),
    );
    let events = record(&manager);
    let finalize = |_| -> fl_base::BoxFuture<'static, _> { Box::pin(async { panic!("broken") }) };
    let job = manager.start_job("true", at(&dir), Some(Box::new(finalize)));
    job.wait(None).await;
    manager.settled_job("job-1").await;
    let expected = ["started job-1", "completed job-1 false 0"];
    assert_eq!(*events.lock().unwrap(), expected);
}

#[tokio::test]
async fn a_confined_job_writes_only_where_it_may() {
    let (dir, outside) = (temp_dir(), temp_dir());
    let Some(sandbox) = confinement(&dir) else {
        return;
    };
    let options = JobOptions {
        sandbox: Some(Arc::new(sandbox)),
        ..at(&dir)
    };
    let away = outside.join("away");
    let command = format!(
        "echo in > here; echo out > '{}' || echo refused",
        away.display()
    );
    let done = manager(|_| {})
        .start_job(&command, options, None)
        .wait(None)
        .await
        .job;
    assert_eq!(done.status, JobStatus::Exited, "{done:?}");
    assert!(done.log.contains("refused"));
    assert!(dir.join("here").exists() && !away.exists());
}
