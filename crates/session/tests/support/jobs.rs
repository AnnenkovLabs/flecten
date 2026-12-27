//! Background commands that end when the test says so.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fl_base::json::JsonObject;
use fl_base::{BoxFuture, Error, Result};
use fl_events::job::JobStatus;
use fl_ports::{
    Job, JobFinalizer, JobOptions, JobSnapshot, JobWait, KillSignal, Subscription, TerminalEvent,
    TerminalLimits, TerminalSession, TerminalSettings, TerminalSnapshot, TerminalStart, Terminals,
    TerminalsEvent,
};

use super::lock;

type Listener = Arc<dyn Fn(&TerminalsEvent) + Send + Sync>;

#[derive(Default)]
pub struct Jobs {
    listeners: Arc<Mutex<Vec<Listener>>>,
    running: Mutex<Vec<JobSnapshot>>,
    closed: Mutex<bool>,
    /// A terminal is open.
    pub terminal: AtomicBool,
}

struct FakeJob(JobSnapshot);

impl Job for FakeJob {
    fn snapshot(&self) -> JobSnapshot {
        self.0.clone()
    }

    fn wait(&self, _: Option<Duration>) -> BoxFuture<'static, JobWait> {
        let job = self.0.clone();
        Box::pin(async move {
            JobWait {
                job,
                timed_out: true,
            }
        })
    }

    fn stop(&self) -> BoxFuture<'static, JobSnapshot> {
        let job = JobSnapshot {
            status: JobStatus::Stopped,
            ..self.0.clone()
        };
        Box::pin(async move { job })
    }

    fn on_finished(&self, _: Box<dyn FnOnce(JobSnapshot) + Send + Sync>) -> Subscription {
        Subscription::none()
    }
}

/// An open terminal that nobody uses.
struct FakeTerminal;

impl TerminalSession for FakeTerminal {
    fn id(&self) -> &str {
        "server"
    }

    fn pid(&self) -> Option<u32> {
        None
    }

    fn shell_path(&self) -> &str {
        "/bin/sh"
    }

    fn write(&self, _: &str) -> Result<()> {
        Ok(())
    }

    fn resize(&self, _: u16, _: u16) -> Result<()> {
        Ok(())
    }

    fn kill(&self, _: KillSignal) {}

    fn on_event(&self, _: Arc<dyn Fn(&TerminalEvent) + Send + Sync>) -> Subscription {
        Subscription::none()
    }

    fn output_cursor(&self) -> u64 {
        0
    }

    fn output_since(&self, _: u64) -> String {
        String::new()
    }

    fn snapshot(&self) -> TerminalSnapshot {
        unimplemented!("nobody looks at it")
    }

    fn waits_for_input(&self) -> BoxFuture<'static, bool> {
        Box::pin(async { false })
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

impl Jobs {
    fn tell(&self, event: &TerminalsEvent) {
        let listeners = lock(&self.listeners).clone();
        for listener in listeners {
            listener(event);
        }
    }

    /// Starts a command that runs until `finish`.
    pub fn begin(&self, id: &str, command: &str) {
        let job = JobSnapshot {
            id: id.into(),
            command: command.into(),
            cwd: "/work".into(),
            status: JobStatus::Running,
            pid: Some(1),
            started_at: fl_base::time::now_ms(),
            finished_at: None,
            exit_code: None,
            signal: None,
            timed_out: false,
            persistent: false,
            log: String::new(),
            log_bytes: 0,
            dropped_bytes: 0,
            truncated: false,
            error: None,
        };
        lock(&self.running).push(job.clone());
        self.tell(&TerminalsEvent::JobStarted { job });
    }

    pub fn finish(&self, id: &str, log: &str) {
        let job = {
            let mut running = lock(&self.running);
            let job = running.iter_mut().find(|job| job.id == id).expect("a job");
            job.status = JobStatus::Exited;
            job.finished_at = Some(fl_base::time::now_ms());
            job.exit_code = Some(0);
            job.log = log.into();
            job.clone()
        };
        self.tell(&TerminalsEvent::JobCompleted {
            job,
            notify: true,
            extra: Some(JsonObject::new()),
        });
    }

    pub fn is_closed(&self) -> bool {
        *lock(&self.closed)
    }
}

impl Terminals for Jobs {
    fn settings(&self) -> TerminalSettings {
        TerminalSettings {
            shell: "/bin/sh".into(),
            env_allowlist: Vec::new(),
            scrollback: 100,
            command_timeout: Duration::from_secs(1),
            session_timeout: None,
            job_wait: Duration::from_secs(1),
            job_timeout: None,
            ansi: false,
            notifications: true,
            default_persistent: false,
            max_log_bytes: 1000,
            limits: TerminalLimits {
                max_processes: 1,
                max_memory_bytes: 1,
                ports: None,
            },
        }
    }

    fn configure(&self, _: TerminalSettings) {}

    fn create(&self, _: &str, _: TerminalStart) -> Result<Arc<dyn TerminalSession>> {
        Err(Error::internal("no terminals here"))
    }

    fn get(&self, _: &str) -> Option<Arc<dyn TerminalSession>> {
        None
    }

    fn list(&self) -> Vec<Arc<dyn TerminalSession>> {
        let open = self.terminal.load(Ordering::SeqCst);
        open.then(|| Arc::new(FakeTerminal) as _)
            .into_iter()
            .collect()
    }

    fn close<'a>(&'a self, _: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    fn close_all(&self) -> BoxFuture<'static, ()> {
        *lock(&self.closed) = true;
        lock(&self.running).clear();
        Box::pin(async {})
    }

    fn start_job(&self, _: &str, _: JobOptions, _: Option<JobFinalizer>) -> Arc<dyn Job> {
        unimplemented!("the tests call begin")
    }

    fn get_job(&self, id: &str) -> Option<Arc<dyn Job>> {
        self.list_jobs()
            .into_iter()
            .find(|job| job.snapshot().id == id)
    }

    fn list_jobs(&self) -> Vec<Arc<dyn Job>> {
        let jobs = lock(&self.running).clone();
        jobs.into_iter()
            .map(|job| Arc::new(FakeJob(job)) as _)
            .collect()
    }

    fn settled_job(&self, _: &str) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }

    fn on_event(&self, listener: Listener) -> Subscription {
        lock(&self.listeners).push(listener);
        let listeners = self.listeners.clone();
        Subscription::new(Box::new(move || lock(&listeners).clear()))
    }
}
