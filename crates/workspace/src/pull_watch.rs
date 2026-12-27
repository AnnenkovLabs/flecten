//! Looks at watched pull requests and wakes their chats with what is new.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::task::TaskScope;
use fl_base::time::{iso, now_ms, parse_iso};
use fl_base::{Abort, BoxFuture, Error, Result, prompt};
use fl_events::command::{Command, RunCommand};
use fl_events::{Event, EventKind, RoutedCommand, RunStopReason};
use fl_git::github::{
    FailureKind, NewsItem, NewsKind, PullSnapshot, collect_news, failure_kind, read_pull_snapshot,
};
use fl_ports::GitHubRepo;
use fl_proto_services::git::{Pull, PullCheckState, PullChecks, PullNews, PullState};
use tokio::sync::oneshot;

use crate::pull_links::{PullLinkStore, StoredLink};

mod read;
mod wake;

const TICK: Duration = Duration::from_secs(1);
const PENDING: i64 = 30_000;
const IDLE: i64 = 120_000;
const UNWATCHED: i64 = 300_000;
const MAX_BACKOFF: i64 = 900_000;
const MAX_READS: usize = 4;
const MAX_ROUNDS: u32 = 10;
/// A chat that slept this long is not in a circle of its own pushes.
const ROUND_BREAK: i64 = 24 * 60 * 60 * 1000;

/// Whether a chat works or waits for the person.
pub type Busy = Arc<dyn Fn(String) -> BoxFuture<'static, Result<bool>> + Send + Sync>;
/// Hands a command to the session pool.
pub type StartRun = Arc<dyn Fn(RoutedCommand) -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// Whether an end is the chat's own work: `(session, key)`.
pub type SuppressEnd = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

/// What the watch needs from the rest of the runtime.
pub struct PullWatchOptions {
    pub project: PathBuf,
    pub links: PullLinkStore,
    pub trusted: Arc<dyn Fn() -> bool + Send + Sync>,
    pub busy: Busy,
    pub send: StartRun,
    /// Whether the end of this pull request is the work of the chat itself: `(session, key)`.
    pub suppress_end: SuppressEnd,
    pub error: Arc<dyn Fn(Error) + Send + Sync>,
}

#[derive(Debug, Clone, Copy)]
struct Polling {
    next: i64,
    delay: i64,
    failures: u32,
    terminal_failures: u32,
}

/// Where a run that the watch started stands.
#[derive(Debug, Clone, Copy, Default)]
struct Origin {
    starting: bool,
    talker: bool,
    worker: bool,
    stopped: bool,
}

type Id = (String, String);

#[derive(Default)]
struct State {
    polls: HashMap<Id, Polling>,
    /// Repositories being read, one at a time each.
    reading: HashSet<String>,
    /// Chats whose news wait for their run to end.
    waiting: HashSet<String>,
    sending: HashSet<String>,
    origin: HashMap<String, Origin>,
}

struct Inner {
    options: PullWatchOptions,
    scope: TaskScope,
    state: Mutex<State>,
}

#[derive(Clone)]
struct Entry {
    session: String,
    key: String,
    link: StoredLink,
}

fn host_of(pull: &Pull) -> String {
    url::Url::parse(&pull.url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_default()
}

fn period(watching: bool, pull: &Pull) -> i64 {
    match (watching, pull.checks) {
        (false, _) => UNWATCHED,
        (true, PullChecks::Pending) => PENDING,
        (true, _) => IDLE,
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn live(&self) -> bool {
        !self.scope.abort().is_aborted() && (self.options.trusted)()
    }

    fn report(&self, result: Result<()>) {
        if let Err(error) = result
            && !self.scope.abort().is_aborted()
        {
            (self.options.error)(error);
        }
    }

    fn held(&self, session: &str) -> bool {
        let state = self.state();
        state.waiting.contains(session) || state.sending.contains(session)
    }

    async fn wait_if_busy(&self, session: &str) -> Result<bool> {
        let busy = (self.options.busy)(session.to_owned()).await?;
        if busy {
            self.state().waiting.insert(session.to_owned());
        }
        Ok(busy)
    }

    async fn process(
        self: &Arc<Self>,
        entry: Entry,
        poll: &mut Polling,
        delivering: bool,
    ) -> Result<()> {
        if entry.link.unavailable != Some(true) {
            match self.read(&entry.link.pull).await {
                Ok(snapshot) => {
                    if !self.live() {
                        return Ok(());
                    }
                    poll.failures = 0;
                    poll.terminal_failures = 0;
                    poll.next = now_ms() + period(entry.link.watching, &snapshot.detail.pull);
                    self.apply(&entry, poll, snapshot).await?;
                }
                Err(error) => return self.failed(&entry, poll, &error).await,
            }
        }
        let latest = self
            .entries()
            .await?
            .into_iter()
            .find(|item| item.session == entry.session && item.key == entry.key);
        let session = &entry.session;
        let Some(latest) = latest.filter(|latest| latest.link.has_pending()) else {
            return Ok(());
        };
        if self.held(session) || self.wait_if_busy(session).await? {
            return Ok(());
        }
        // A poll that just found news reads the pull request again before it starts the run.
        if !delivering && latest.link.unavailable != Some(true) {
            match self.read(&latest.link.pull).await {
                Ok(snapshot) => {
                    if !self.live() {
                        return Ok(());
                    }
                    self.apply(&latest, poll, snapshot).await?;
                }
                Err(error) => return self.failed(&latest, poll, &error).await,
            }
        }
        if self.wait_if_busy(session).await?
            || !self.live()
            || self.state().sending.contains(session)
        {
            return Ok(());
        }
        self.wake(&latest, poll).await
    }

    fn kick(inner: &Arc<Self>) {
        let work = Self::poll(inner.clone());
        let reporter = inner.clone();
        inner.scope.spawn(
            "poll of pull requests",
            Box::pin(async move {
                let result = work.await;
                reporter.report(result);
            }),
        );
    }

    /// Starts the reads that are due and ends when they have.
    fn poll(inner: Arc<Self>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async move {
            if !inner.live() {
                return Ok(());
            }
            let entries = inner.entries().await?;
            if !inner.live() {
                return Ok(());
            }
            let mut started = Vec::new();
            {
                let mut state = inner.state();
                let current: HashSet<Id> = entries
                    .iter()
                    .map(|entry| (entry.session.clone(), entry.key.clone()))
                    .collect();
                state.polls.retain(|id, _| current.contains(id));
                let now = now_ms();
                for entry in entries {
                    if state.reading.len() >= MAX_READS {
                        break;
                    }
                    let link = &entry.link;
                    let repo = format!("{}/{}", host_of(&link.pull), link.pull.repo.to_lowercase());
                    if state.reading.contains(&repo) {
                        continue;
                    }
                    let id = (entry.session.clone(), entry.key.clone());
                    let poll = state.polls.get(&id).copied().unwrap_or(Polling {
                        next: 0,
                        delay: period(link.watching, &link.pull),
                        failures: 0,
                        terminal_failures: 0,
                    });
                    let pending = link.has_pending()
                        && !state.waiting.contains(&entry.session)
                        && !state.sending.contains(&entry.session);
                    if !link.watching && !link.has_pending() && link.pull.state != PullState::Open {
                        continue;
                    }
                    if poll.next > now && (!pending || poll.failures > 0) {
                        continue;
                    }
                    state.polls.insert(id.clone(), poll);
                    state.reading.insert(repo.clone());
                    let (done, ended) = oneshot::channel::<()>();
                    started.push(ended);
                    let task = inner.clone();
                    let mut poll = poll;
                    inner.scope.spawn(
                        "read of a pull request",
                        Box::pin(async move {
                            let result = task.process(entry, &mut poll, pending).await;
                            task.put(&id, poll);
                            task.state().reading.remove(&repo);
                            task.report(result);
                            drop(done);
                        }),
                    );
                }
            }
            for ended in started {
                let _ = ended.await;
            }
            Ok(())
        })
    }

    async fn stop_watching(&self, session: &str) -> Result<()> {
        self.state().waiting.remove(session);
        for entry in self.entries().await? {
            if entry.session == session {
                let edit = Box::new(|link: &mut StoredLink| {
                    link.watching = false;
                    link.pending = Some(Vec::new());
                });
                self.options.links.update(session, &entry.key, edit).await?;
            }
        }
        Ok(())
    }
}

/// Polls on its own once a second until it is disposed.
#[derive(Clone)]
pub struct PullWatch(Arc<Inner>);

impl PullWatch {
    /// Must be called inside a tokio runtime.
    pub fn new(options: PullWatchOptions) -> Self {
        let inner = Arc::new(Inner {
            options,
            scope: TaskScope::new(&Abort::new()),
            state: Mutex::default(),
        });
        let timer = Arc::downgrade(&inner);
        let abort = inner.scope.abort().clone();
        inner.scope.spawn(
            "timer of the pull request watch",
            Box::pin(async move {
                while abort.sleep(TICK).await.is_ok() {
                    let Some(inner) = timer.upgrade() else {
                        break;
                    };
                    Inner::kick(&inner);
                }
            }),
        );
        Self(inner)
    }

    /// Reads this link again at once.
    pub fn refresh(&self, session_id: &str, key: &str) {
        let id = (session_id.to_owned(), key.to_owned());
        self.0.state().polls.remove(&id);
        Inner::kick(&self.0);
    }

    /// The person stopped the chat: a run of the watch that ends by it turns the watch off.
    pub fn request_stop(&self, session_id: &str, worker_only: bool) {
        if let Some(origin) = self.0.state().origin.get_mut(session_id)
            && (origin.worker || (!worker_only && (origin.starting || origin.talker)))
        {
            origin.stopped = true;
        }
    }

    pub fn poll(&self) -> BoxFuture<'static, Result<()>> {
        Inner::poll(self.0.clone())
    }

    /// Follows the runs of the chats.
    pub fn note(&self, event: &Event) {
        let Some(session) = event.session() else {
            return;
        };
        let (worker, leaf) = match &event.kind {
            EventKind::WorkerEvent { event } => (true, &event.kind),
            kind => (false, kind),
        };
        let mut state = self.0.state();
        if let EventKind::SessionStarted(started) = leaf
            && let Some(origin) = state.origin.get_mut(session)
        {
            if worker {
                origin.worker |= origin.talker;
            } else if started.internal == Some(true) && origin.starting {
                origin.starting = false;
                origin.talker = true;
            } else if started.internal != Some(true) {
                state.origin.remove(session);
            }
        }
        let EventKind::SessionFinished { result } = leaf else {
            return;
        };
        if let Some(origin) = state.origin.get_mut(session)
            && (if worker { origin.worker } else { origin.talker })
        {
            if result.stop_reason == RunStopReason::Stopped && origin.stopped {
                state.origin.remove(session);
                drop(state);
                let inner = self.0.clone();
                let session = session.to_owned();
                self.0.scope.spawn(
                    "end of a watch",
                    Box::pin(async move {
                        let result = inner.stop_watching(&session).await;
                        inner.report(result);
                    }),
                );
                return;
            }
            if worker {
                origin.worker = false;
            } else {
                origin.talker = false;
            }
            if !origin.worker && !origin.talker {
                state.origin.remove(session);
            }
        }
        if state.waiting.remove(session) {
            drop(state);
            Inner::kick(&self.0);
        }
    }

    /// Stops the reads and waits for them.
    pub fn dispose(&self) -> BoxFuture<'static, ()> {
        self.0.scope.dispose(Duration::from_secs(5))
    }
}
