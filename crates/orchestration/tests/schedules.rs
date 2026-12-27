use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::testing::TempDir;
use fl_base::time::{iso, parse_iso};
use fl_base::{BoxFuture, Error};
use fl_events::job::{JobStatus, JobView};
use fl_events::subagent::{SubagentRunResult, SubagentUsage};
use fl_events::{EventKind, RunStopReason};
use fl_orchestration::{ScheduleOptions, ScheduleService, schedule_commands};
use fl_ports::{CommandInput, Job, JobSnapshot, JobWait, Monitors, Subscription, codes};
use fl_proto_services::schedule::{ScheduleOutcome, SchedulePauseReason};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use crate::support::{Fake, MINUTE, Play, config, folder, lock, until};

const DAY: i64 = 1440 * MINUTE;

struct Setup {
    cwd: TempDir,
    fake: Fake,
    now: Arc<AtomicI64>,
    said: Arc<Mutex<Vec<Value>>>,
}

/// Noon of 8 January 2027 here.
fn noon() -> i64 {
    let at = date(2027, 1, 8)
        .at(12, 0, 0, 0)
        .to_zoned(TimeZone::system())
        .unwrap();
    at.timestamp().as_millisecond()
}

fn setup() -> Setup {
    let cwd = folder();
    let fake = Fake::new(&cwd, config(&cwd.join("sandboxes")));
    *lock(&fake.0.play) = Play::Ends(RunStopReason::Done, String::new());
    fake.chat("s_one", "Hi.");
    Setup {
        cwd,
        fake,
        now: Arc::new(AtomicI64::new(noon())),
        said: Arc::default(),
    }
}

impl Setup {
    fn open(&self) -> Arc<ScheduleService> {
        let (now, said) = (Arc::clone(&self.now), Arc::clone(&self.said));
        let settings = Arc::new(self.fake.clone());
        ScheduleService::new(ScheduleOptions {
            cwd: self.cwd.to_path_buf(),
            config: Arc::new(move || fl_ports::ModelSelection::config(&*settings, None)),
            pool: Arc::new(self.fake.clone()),
            models: Arc::new(self.fake.clone()),
            names: Arc::new(self.fake.clone()),
            trusted: Arc::new(|| true),
            broadcast: Arc::new(move |message| lock(&said).push(message)),
            clock: Arc::new(move || now.load(Ordering::Relaxed)),
        })
    }

    fn time(&self) -> i64 {
        self.now.load(Ordering::Relaxed)
    }

    async fn step(&self, service: &ScheduleService, ms: i64) {
        self.now.fetch_add(ms, Ordering::Relaxed);
        service.tick().await.unwrap();
        service.idle().await;
    }

    async fn wake(&self, service: &ScheduleService, title: &str, minutes: i64) {
        let at = iso(self.time() + minutes * MINUTE);
        let prompt = format!("Do {title}.");
        let wake = json!({ "sessionId": "s_one", "wake": true, "title": title, "prompt": prompt, "at": at });
        service.save(wake).await.unwrap();
    }

    fn prompts(&self) -> Vec<String> {
        self.fake
            .runs()
            .into_iter()
            .map(|(_, run)| run.prompt)
            .collect()
    }
}

async fn titles(service: &ScheduleService) -> Vec<String> {
    service
        .list()
        .await
        .unwrap()
        .into_iter()
        .map(|view| view.entry.title)
        .collect()
}

fn read(cwd: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(cwd.join(".flecten/schedules.json")).unwrap())
        .unwrap()
}

#[tokio::test]
async fn a_new_wake_up_replaces_the_waiting_one_runs_internally_and_removes_itself() {
    let setup = setup();
    let service = setup.open();
    setup.wake(&service, "first", 5).await;
    setup.wake(&service, "second", 10).await;
    assert_eq!(titles(&service).await, ["second"]);
    assert!(service.holds().await.unwrap());
    setup.step(&service, 10 * MINUTE).await;
    let runs = setup.fake.runs();
    assert_eq!(runs.len(), 1);
    let (chat, run) = &runs[0];
    assert!(chat == "s_one" && run.internal);
    assert!(run.prompt.contains("Do second.") && !run.prompt.contains("Late by"));
    assert!(titles(&service).await.is_empty());
    assert!(!service.holds().await.unwrap());
}

#[tokio::test]
async fn a_busy_chat_gets_everything_that_waited_in_one_run() {
    let setup = setup();
    let service = setup.open();
    setup.wake(&service, "deploy", 5).await;
    let issues = json!({ "sessionId": "s_one", "title": "issues", "prompt": "Go through new issues.", "cron": "5 12 * * *" });
    service.save(issues).await.unwrap();
    lock(&setup.fake.0.busy).insert("s_one".to_owned());
    setup.step(&service, 6 * MINUTE).await;
    assert!(setup.prompts().is_empty());
    lock(&setup.fake.0.busy).clear();
    setup.step(&service, MINUTE).await;
    let prompts = setup.prompts();
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("Do deploy.") && prompts[0].contains("Go through new issues."));
    let entry = service.list().await.unwrap().remove(0).entry;
    let last = entry.last_run.unwrap();
    assert!(last.chat == "s_one" && last.outcome == ScheduleOutcome::Done);
    assert!(parse_iso(&entry.next_run.unwrap()).unwrap() > setup.time());
}

#[tokio::test]
async fn entries_survive_a_restart_run_late_once_and_not_after_seven_days() {
    let setup = setup();
    let first = setup.open();
    let daily = json!({ "sessionId": "s_one", "newChat": true, "title": "daily", "prompt": "Daily.", "cron": "0 9 * * *" });
    first.save(daily).await.unwrap();
    first.dispose().await;
    setup.now.fetch_add(3 * DAY, Ordering::Relaxed);
    let second = setup.open();
    setup.step(&second, 0).await;
    setup.step(&second, 0).await;
    let runs = setup.fake.runs();
    assert_eq!(runs.len(), 1);
    assert!(
        runs[0].1.prompt.contains("Late by: 2 days"),
        "{}",
        runs[0].1.prompt
    );
    assert_ne!(runs[0].0, "s_one");
    second.dispose().await;
    setup.now.fetch_add(30 * DAY, Ordering::Relaxed);
    let third = setup.open();
    setup.step(&third, 0).await;
    assert_eq!(setup.fake.runs().len(), 1);
    let entry = third.list().await.unwrap().remove(0).entry;
    assert!(parse_iso(&entry.next_run.unwrap()).unwrap() > setup.time());
    assert_eq!(read(&setup.cwd)["schedules"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn three_failures_pause_an_entry_and_say_why_and_resuming_clears_it() {
    let setup = setup();
    *lock(&setup.fake.0.play) = Play::Ends(RunStopReason::Error, "no credit".to_owned());
    let service = setup.open();
    let often =
        json!({ "sessionId": "s_one", "title": "often", "prompt": "Look.", "cron": "* * * * *" });
    let id = service.save(often).await.unwrap().entry.id;
    for _ in 0..4 {
        setup.step(&service, MINUTE).await;
    }
    let entry = service.list().await.unwrap().remove(0).entry;
    assert!(!entry.enabled && entry.failures == 3);
    let paused = entry.paused.unwrap();
    assert_eq!(paused.reason, SchedulePauseReason::Failures);
    assert_eq!(paused.detail.as_deref(), Some("no credit"));
    let resumed = service
        .save(json!({ "id": id, "enabled": true }))
        .await
        .unwrap()
        .entry;
    assert!(resumed.enabled && resumed.failures == 0);
}

#[tokio::test]
async fn deleting_a_chat_removes_what_targets_it() {
    let setup = setup();
    let service = setup.open();
    setup.wake(&service, "mine", 5).await;
    let own = json!({ "sessionId": "s_one", "newChat": true, "title": "own chats", "prompt": "x", "cron": "0 9 * * *" });
    service.save(own).await.unwrap();
    service.forget("s_one").await.unwrap();
    assert_eq!(titles(&service).await, ["own chats"]);
}

#[tokio::test]
async fn stopping_a_woken_run_cancels_the_wake_up_it_set() {
    let setup = setup();
    *lock(&setup.fake.0.play) = Play::Works;
    let service = setup.open();
    let check = json!({ "sessionId": "s_one", "title": "check", "prompt": "x", "at": iso(setup.time() + MINUTE) });
    service.save(check).await.unwrap();
    setup.now.fetch_add(MINUTE, Ordering::Relaxed);
    service.tick().await.unwrap();
    until("the run", || !setup.fake.runs().is_empty()).await;
    setup.wake(&service, "again", 5).await;
    setup.fake.finish("s_one", RunStopReason::Stopped, "");
    service.idle().await;
    let entries = service.list().await.unwrap();
    assert!(entries.iter().all(|view| !view.entry.wake));
}

fn job(id: &str) -> JobView {
    serde_json::from_value(json!({
        "id": id, "command": "bun test", "status": "exited", "startedAt": 1, "exitCode": 0,
        "signal": null, "timedOut": false, "durationMs": 1000,
    }))
    .unwrap()
}

#[tokio::test]
async fn a_background_command_wakes_only_an_idle_chat() {
    let setup = setup();
    let service = setup.open();
    let done = || EventKind::JobFinished {
        job: Box::new(job("job-1")),
        notify: true,
        checkpoint: None,
    };
    lock(&setup.fake.0.busy).insert("s_one".to_owned());
    setup.fake.emit("s_one", done());
    lock(&setup.fake.0.busy).clear();
    setup.step(&service, 0).await;
    assert!(setup.prompts().is_empty());
    setup.fake.emit("s_one", done());
    setup.step(&service, 0).await;
    assert!(setup.prompts()[0].contains("Background command finished"));
}

#[tokio::test]
async fn a_subagent_that_ends_wakes_only_an_idle_chat() {
    let setup = setup();
    let service = setup.open();
    let end = |cancelled: bool| EventKind::SubagentFinished {
        id: "sa_one".to_owned(),
        result: Box::new(SubagentRunResult {
            ok: true,
            summary: "Done.".to_owned(),
            data: None,
            error: None,
            usage: SubagentUsage::default(),
        }),
        cancelled,
    };
    setup.fake.emit("s_one", end(true));
    lock(&setup.fake.0.busy).insert("s_one".to_owned());
    setup.fake.emit("s_one", end(false));
    lock(&setup.fake.0.busy).clear();
    setup.step(&service, 0).await;
    assert!(setup.prompts().is_empty());
    setup.fake.emit("s_one", end(false));
    setup.step(&service, 0).await;
    let prompt = setup.prompts().remove(0);
    assert!(prompt.contains("Subagent finished") && prompt.contains("sa_one"));
}

#[tokio::test]
async fn a_new_chat_that_cannot_start_yet_stays_one_chat() {
    let setup = setup();
    *lock(&setup.fake.0.play) = Play::Refused(Error::new(codes::TASK_LIMIT, "Too many chats."));
    let service = setup.open();
    let fresh = json!({ "sessionId": "s_one", "newChat": true, "title": "fresh", "prompt": "x", "model": "test/led", "at": iso(setup.time() + MINUTE) });
    service.save(fresh).await.unwrap();
    for _ in 0..3 {
        setup.step(&service, MINUTE).await;
    }
    let tried = setup.fake.runs();
    assert!(tried.len() > 1);
    assert!(tried.iter().all(|(chat, _)| *chat == tried[0].0));
    let chosen = lock(&setup.fake.0.published).len();
    assert_eq!(chosen, 1, "the model is written down once");
    *lock(&setup.fake.0.play) = Play::Ends(RunStopReason::Done, String::new());
    setup.step(&service, 5 * MINUTE).await;
    assert_eq!(setup.fake.runs().last().unwrap().0, tried[0].0);
    assert_eq!(lock(&setup.fake.0.renamed)[0].1, "fresh");
}

#[tokio::test]
async fn only_a_damaged_file_is_set_aside() {
    let setup = setup();
    let service = setup.open();
    setup.wake(&service, "kept", 5).await;
    service.dispose().await;
    let file = setup.cwd.join(".flecten/schedules.json");
    let set_aside = || {
        let names = std::fs::read_dir(setup.cwd.join(".flecten")).unwrap();
        names
            .filter(|name| {
                name.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains("invalid")
            })
            .count()
    };
    // A folder in its place cannot be read, which says nothing about what was in the file.
    let kept = setup.cwd.join("kept.json");
    std::fs::rename(&file, &kept).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(setup.open().list().await.is_err());
    assert_eq!(set_aside(), 0);
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&kept, &file).unwrap();
    assert_eq!(titles(&setup.open()).await, ["kept"]);
    std::fs::write(&file, "{ not json").unwrap();
    assert!(titles(&setup.open()).await.is_empty());
    assert_eq!(set_aside(), 1);
}

/// A job that a test ends itself.
#[derive(Default)]
struct Watched {
    stopped: std::sync::atomic::AtomicBool,
    #[allow(clippy::type_complexity)]
    finished: Mutex<Option<Box<dyn FnOnce(JobSnapshot) + Send + Sync>>>,
}

impl Watched {
    fn end(&self) {
        let snapshot = self.snapshot();
        if let Some(finished) = lock(&self.finished).take() {
            finished(snapshot);
        }
    }
}

impl Job for Watched {
    fn snapshot(&self) -> JobSnapshot {
        JobSnapshot {
            id: "job-1".to_owned(),
            command: "bun test".to_owned(),
            cwd: String::new(),
            status: JobStatus::Exited,
            pid: None,
            started_at: 1,
            finished_at: Some(2),
            exit_code: Some(0),
            signal: None,
            timed_out: false,
            persistent: false,
            log: String::new(),
            log_bytes: 0,
            dropped_bytes: 0,
            truncated: false,
            error: None,
        }
    }

    fn wait(&self, _: Option<Duration>) -> BoxFuture<'static, JobWait> {
        unreachable!()
    }

    fn stop(&self) -> BoxFuture<'static, JobSnapshot> {
        self.stopped.store(true, Ordering::Relaxed);
        let snapshot = self.snapshot();
        Box::pin(async { snapshot })
    }

    fn on_finished(&self, listener: Box<dyn FnOnce(JobSnapshot) + Send + Sync>) -> Subscription {
        *lock(&self.finished) = Some(listener);
        Subscription::none()
    }
}

#[tokio::test]
async fn a_monitor_joins_close_lines_and_brings_the_exit_to_its_chat() {
    let setup = setup();
    let service = setup.open();
    let feed = service.monitor("s_one", "build", 30, None);
    let job = Arc::new(Watched::default());
    feed.attach(job.clone());
    feed.output("red\ngre");
    setup.step(&service, 500).await;
    assert!(setup.prompts().is_empty());
    feed.output("en\nunfinished");
    setup.step(&service, 2_000).await;
    let first = setup.prompts().remove(0);
    assert!(
        first.contains("red\ngreen") && !first.contains("unfinished"),
        "{first}"
    );
    assert!(service.holds().await.unwrap());
    job.end();
    setup.step(&service, 1).await;
    let last = setup.prompts().pop().unwrap();
    assert!(last.contains("exit code 0"), "{last}");
    assert!(!service.holds().await.unwrap());
}

#[tokio::test]
async fn a_flood_of_lines_ends_the_monitor() {
    let setup = setup();
    let service = setup.open();
    let feed = service.monitor("s_one", "log", 30, None);
    let job = Arc::new(Watched::default());
    feed.attach(job.clone());
    feed.output(&"x\n".repeat(200));
    until("the job to be stopped", || {
        job.stopped.load(Ordering::Relaxed)
    })
    .await;
    setup.step(&service, 2_000).await;
    let prompt = setup.prompts().pop().unwrap();
    assert!(prompt.contains("more than 100 lines"), "{prompt}");
}

#[tokio::test]
async fn the_commands_list_save_and_delete() {
    let setup = setup();
    let service = setup.open();
    let table = schedule_commands(Some(service.clone()));
    let call = async |command: Value| table.call(CommandInput::parse(command).unwrap()).await;
    let save = json!({ "type": "schedules.save", "sessionId": "s_one", "title": "t", "prompt": "p", "cron": "0 9 * * 1-5" });
    let saved = call(save).await.unwrap().unwrap();
    let id = saved["schedule"]["id"].clone();
    let listed = call(json!({ "type": "schedules.list" }))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        listed["schedules"][0]["when"]["days"],
        json!([1, 2, 3, 4, 5])
    );
    assert_eq!(lock(&setup.said)[0]["type"], "schedules.changed");
    let refused = call(json!({ "type": "schedules.save", "id": id, "cron": "61 * * * *" })).await;
    assert!(refused.unwrap_err().message.contains("minute"));
    call(json!({ "type": "schedules.delete", "id": id }))
        .await
        .unwrap();
    assert!(titles(&service).await.is_empty());
    let absent = schedule_commands(None);
    let error = absent.call(CommandInput::parse(json!({ "type": "schedules.list" })).unwrap());
    assert_eq!(
        error.await.unwrap_err().message,
        "Schedules are unavailable in this runtime."
    );
}
