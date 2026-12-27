//! All lines of a profile and what they share.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use fl_atlas::lines::{Files, Presence};
use fl_base::{Abort, BoxFuture, Error, Result, Serializer, redact, task, time};
use fl_events::Event;
use fl_events::event::ErrorEvent;
use fl_ports::GitHubChannel;
use fl_proto_services::lines::{
    LinesJournalKind, LinesLine, LinesSettings, LinesTaskState, LinesTrust,
};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::awareness::Awareness;
use crate::inbox::Inbox;
use crate::jobs::{Jobs, Running};
use crate::line::Line;
use crate::lock;
use crate::options::{Here, Options};
use crate::plugins::Plugins;
use crate::templates::templates;
use crate::wake::Wake;

const EMIT_DELAY: Duration = Duration::from_millis(300);
const TICK: Duration = Duration::from_secs(60);

pub(crate) type Log = Box<dyn Fn(&Event) + Send + Sync>;

/// A line that did not load.
pub(crate) struct Broken {
    /// Its place in the list.
    pub at: usize,
    pub config: LinesLine,
    pub error: Error,
}

/// The lines of a profile with their inbox, presence, plugins and schedule.
pub struct LinesRuntime {
    pub options: Options,
    pub files: Files,
    /// What waits for the person.
    pub inbox: Inbox,
    pub(crate) plugins: Plugins,
    pub(crate) updates: Serializer,
    pub(crate) last_day: Mutex<String>,
    pub(crate) lines: Mutex<Vec<Arc<Line>>>,
    pub(crate) all_paused: AtomicBool,
    /// Lines whose files could not be read; their entry in the list is kept.
    pub(crate) broken: Mutex<Vec<Broken>>,
    presence: Mutex<Presence>,
    awareness: Mutex<Awareness>,
    github: OnceLock<Arc<dyn GitHubChannel>>,
    pub(crate) diagnostics: OnceLock<Log>,
    jobs: Jobs,
    dirty: Arc<Notify>,
    signal: Abort,
}

impl LinesRuntime {
    /// A runtime without lines yet; `init` loads them.
    pub fn new(options: Options) -> Result<Arc<Self>> {
        let files = Files::new(options.cwd.clone());
        Ok(Arc::new(Self {
            presence: Mutex::new(Presence::new(files.clone())?),
            files,
            inbox: Inbox::default(),
            plugins: Plugins::default(),
            updates: Serializer::new(),
            last_day: Mutex::new(time::local_date(time::now_ms())),
            lines: Mutex::default(),
            all_paused: AtomicBool::new(false),
            broken: Mutex::default(),
            awareness: Mutex::default(),
            github: OnceLock::new(),
            diagnostics: OnceLock::new(),
            jobs: Jobs::new(),
            dirty: Arc::new(Notify::new()),
            signal: Abort::new(),
            options,
        }))
    }

    /// Connects GitHub. Call it before `init`; without it the lines work without GitHub.
    pub fn connect_github(&self, channel: Arc<dyn GitHubChannel>) {
        let _ = self.github.set(channel);
    }

    pub(crate) fn github(&self) -> Option<&Arc<dyn GitHubChannel>> {
        self.github.get()
    }

    /// The settings shared by every line.
    pub fn settings(&self) -> LinesSettings {
        (self.options.config)().lines.clone().unwrap_or_default()
    }

    /// The lines in the order the person arranged them.
    pub fn lines(&self) -> Vec<Arc<Line>> {
        lock(&self.lines).clone()
    }

    /// The first line, which answers for everything that names none.
    pub fn first(&self) -> Result<Arc<Line>> {
        let first = lock(&self.lines).first().cloned();
        first.ok_or_else(|| Error::invalid("At least one line is required."))
    }

    /// The line with this id.
    pub fn find(&self, id: &str) -> Result<Arc<Line>> {
        let found = lock(&self.lines).iter().find(|line| line.id == id).cloned();
        found.ok_or_else(|| Error::invalid("Unknown line."))
    }

    /// The line whose chat has this session, or the first line without one.
    pub fn by_session(&self, id: Option<&str>) -> Result<Arc<Line>> {
        let Some(id) = id.filter(|id| !id.is_empty()) else {
            return self.first();
        };
        let found = lock(&self.lines)
            .iter()
            .find(|line| line.session_id == id)
            .cloned();
        found.ok_or_else(|| Error::invalid("Choose a Lines conversation."))
    }

    /// Whether everything is paused.
    pub fn paused(&self) -> bool {
        self.all_paused.load(Ordering::SeqCst)
    }

    /// Whether `stop` has begun.
    pub(crate) fn stopping(&self) -> bool {
        self.signal.is_aborted()
    }

    pub(crate) fn presence(&self) -> MutexGuard<'_, Presence> {
        lock(&self.presence)
    }

    pub(crate) fn awareness(&self) -> MutexGuard<'_, Awareness> {
        lock(&self.awareness)
    }

    pub(crate) fn here(&self) -> Here {
        let settings = self.settings();
        let presence = self.presence();
        Here {
            device: presence.value.device,
            state: presence.value.state,
            quiet: presence.quiet(&settings),
            last_writer: presence.counts.last_writer,
        }
    }

    /// Lets work go on beside the call; `stop` waits for it and a failure is shown to the person.
    pub fn background(&self, job: BoxFuture<'static, Result<()>>) {
        self.watched(None, job);
    }

    /// The same for work of one line: the count of its jobs and the end of the line, after which a
    /// failure means nothing.
    pub(crate) fn watched(
        &self,
        line: Option<(Running, Abort)>,
        job: BoxFuture<'static, Result<()>>,
    ) {
        let (pool, signal) = (self.options.pool.clone(), self.signal.clone());
        let running = self.jobs.running();
        let job = async move {
            let _running = running;
            let Err(error) = job.await else { return };
            let ended = line.as_ref().is_some_and(|(_, ended)| ended.is_aborted());
            if ended || signal.is_aborted() {
                return;
            }
            let error = ErrorEvent {
                code: "run_failed".to_owned(),
                message: redact::redact(&format!("Error: {}", error.message)).into_owned(),
                ..ErrorEvent::default()
            };
            pool.publish(Event::new("", error.into()));
        };
        task::spawn("lines.job", Box::pin(job));
    }

    /// Tells the window about a change soon. Safe while anything here is locked.
    pub fn changed(&self) {
        self.dirty.notify_one();
    }

    pub(crate) fn on_change(&self) -> Arc<dyn Fn() + Send + Sync> {
        let dirty = self.dirty.clone();
        Arc::new(move || dirty.notify_one())
    }

    /// Everything the window shows of Lines.
    pub fn state(&self) -> Result<Value> {
        let paused = self.paused();
        let mut lines = Vec::new();
        let mut snoozes = Vec::new();
        for line in self.lines() {
            lines.push(lock(&line.book).state(paused)?);
            snoozes.extend(line.snoozes.items().into_iter().map(|item| {
                json!({ "lineId": line.id, "toolCallId": item.tool_call_id, "until": item.until })
            }));
        }
        let (rhythm, presence) = {
            let presence = self.presence();
            (presence.rhythm.clone(), presence.value.clone())
        };
        Ok(json!({
            "settings": self.settings(),
            "paused": paused,
            "lines": lines,
            "rhythm": rhythm,
            "presence": presence,
            "inbox": self.inbox.list(&self.lines()),
            "templates": templates()?,
            "plugins": self.plugins.state(),
            "snoozes": snoozes,
        }))
    }

    /// Starts the schedule and greets the person in lines that have no chat yet.
    pub fn start(self: &Arc<Self>) {
        for broken in lock(&self.broken).iter() {
            let (name, error) = (&broken.config.name, &broken.error.message);
            let text = format!("The line {name} is off, its files cannot be read: {error}");
            self.background(Box::pin(std::future::ready(Err(Error::invalid(text)))));
        }
        self.background(Box::pin(self.clone().rebuild_inbox()));
        self.background(Box::pin(self.clone().start_queued()));
        self.background(Box::pin(self.clone().find_lost_tasks()));
        if let Some(github) = self.github() {
            github.start();
        }
        for line in self.lines() {
            line.background(line.clone().greet());
            let owed = line.clone();
            line.background(Box::pin(async move {
                owed.run_owed(time::now_ms(), true).await
            }));
        }
        let home = self.clone();
        self.jobs.start(
            "lines.schedule",
            Box::pin(async move {
                while home.signal.sleep(TICK).await.is_ok() {
                    home.background(Box::pin(home.clone().tick()));
                }
            }),
        );
    }

    /// Sends the state after changes. A new change starts the wait again.
    pub(crate) fn tell_changes(self: &Arc<Self>) {
        let home = self.clone();
        self.jobs.start(
            "lines.changes",
            Box::pin(async move {
                let stopped = home.signal.cancelled();
                tokio::pin!(stopped);
                loop {
                    tokio::select! {
                        () = home.dirty.notified() => {}
                        _ = &mut stopped => return,
                    }
                    loop {
                        tokio::select! {
                            () = home.dirty.notified() => {}
                            () = tokio::time::sleep(EMIT_DELAY) => break,
                            _ = &mut stopped => return,
                        }
                    }
                    if let Ok(state) = home.state() {
                        (home.options.emit)(state);
                    }
                }
            }),
        );
    }

    /// Queued tasks start once their computer is online; a slow one holds up only its own line.
    pub(crate) async fn start_queued(self: Arc<Self>) -> Result<()> {
        let lines = self.lines();
        let starts = lines.iter().filter(|line| !line.paused()).map(|line| {
            let home = self.clone();
            async move {
                // A task that could not start wakes its line like any that failed.
                for (task, reason) in line.tasks.start_queued(&line.signal).await? {
                    let mut wake = Wake::new(
                        LinesJournalKind::Task,
                        task.project.clone(),
                        LinesTrust::Relay,
                        format!("queued/{}", task.session_id),
                        reason,
                    );
                    wake.project = Some(task.project.clone());
                    wake.session_id = Some(task.session_id.clone());
                    wake.state = Some(LinesTaskState::Failed);
                    wake.reason = Some(LinesTaskState::Failed.as_str().to_owned());
                    home.wake_for_task(line.clone(), task, wake).await?;
                }
                Ok::<_, Error>(())
            }
        });
        futures_util::future::try_join_all(starts).await?;
        Ok(())
    }

    /// Requests that wait on the person are read from the tasks' own state, so a restart loses none.
    async fn rebuild_inbox(self: Arc<Self>) -> Result<()> {
        for line in self.lines() {
            let signal = line.signal.with_timeout(Duration::from_secs(60));
            for (task, request) in line.tasks.pending(&signal).await {
                self.inbox.add(&line, &request, Some(&task));
            }
        }
        Ok(())
    }

    /// Ends every line and waits for what they still do.
    pub fn stop(self: &Arc<Self>) -> BoxFuture<'static, Result<()>> {
        let home = self.clone();
        // It finishes even when the caller gives up waiting.
        task::detached(
            "lines.stop",
            Box::pin(async move {
                home.signal.cancel();
                if let Some(github) = home.github() {
                    github.stop();
                }
                let lines = home.lines();
                let ends = lines.iter().map(|line| line.stop(false));
                let ends = futures_util::future::join_all(ends);
                let (ended, ()) = tokio::join!(ends, home.plugins.stop());
                home.jobs.settled().await;
                home.files.settled().await;
                // Each line knows the runtime, so this lets both go.
                lock(&home.lines).clear();
                ended.into_iter().collect()
            }),
        )
    }
}
