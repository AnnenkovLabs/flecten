//! The pull requests of the project: reading and writing them, which chat owns which, and the
//! worktrees they are checked out in.

mod actions;
mod checkout;
mod watching;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use fl_base::paths::project_paths;
use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Result, codes};
use fl_events::event::ErrorEvent;
use fl_events::{Command, Event, EventKind, RoutedCommand};
use fl_exec::sandbox::{SandboxManager, SandboxManagerOptions, SandboxRegistry};
use fl_git::git::{Binary, OpenPullInput, RunOptions, read_git_state, run};
use fl_git::github::{FailureKind, OpenPullOptions, access, failure, open_pull, pull_of_branch};
use fl_ports::{GitHubRepo, PullCreated, SessionPool, Subscription};
use fl_proto_services::git::{GitEvent, GitHubAccess, GitRemote, GitStatus, Pull, PullLinks};
use indexmap::IndexMap;
use tokio::sync::OnceCell;

use crate::listeners::{GitListener, Listeners};
use crate::pull_links::PullLinkStore;
use crate::pull_watch::{PullWatch, PullWatchOptions};

const BRANCH_PULL_TTL: Duration = Duration::from_secs(120);
const BRANCH_PULL_LIMIT: usize = 32;
const DISCOVERY_TOOLS: [&str; 3] = ["bash", "terminal", "github"];

/// What the pull requests need from the rest of the runtime.
pub struct PullServiceOptions {
    pub project: PathBuf,
    pub pool: Arc<dyn SessionPool>,
    pub trusted: Arc<dyn Fn() -> bool + Send + Sync>,
    pub sandbox_root: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    pub git_status:
        Arc<dyn Fn(Option<String>) -> BoxFuture<'static, Result<GitStatus>> + Send + Sync>,
    pub git_changed: Arc<dyn Fn(PathBuf) + Send + Sync>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

type Lookup = Arc<OnceCell<Option<Pull>>>;

#[derive(Default)]
struct Chats {
    /// Ran a tool that can open or merge a pull request.
    used: HashSet<String>,
    deleted: HashSet<String>,
    /// Pull requests a chat is closing or merging itself: `(key, chat)`, the panel without one.
    suppressed: Vec<(String, Option<String>)>,
}

struct Inner {
    options: PullServiceOptions,
    links: PullLinkStore,
    manager: SandboxManager,
    registry: SandboxRegistry,
    lifetime: Abort,
    chats: Mutex<Chats>,
    /// What GitHub said about a branch head, "no pull request" included: every status asks.
    branch_pulls: Mutex<IndexMap<String, (Instant, Lookup)>>,
    listeners: Listeners,
    watch: PullWatch,
    subscription: Mutex<Option<Subscription>>,
}

/// Cloning shares the service.
#[derive(Clone)]
pub struct PullService(Arc<Inner>);

/// Whether the chat does anything or waits for the person.
async fn busy(pool: Arc<dyn SessionPool>, session: String) -> Result<bool> {
    let find = || {
        pool.activity()
            .into_iter()
            .find(|entry| entry.session_id == session)
    };
    if find().is_none() {
        pool.send(RoutedCommand {
            session_id: Some(session.clone()),
            command: Command::Status,
        })
        .await?;
    }
    let waiting = find().is_some_and(|entry| {
        let peek = entry.peek;
        let asks = peek
            .state
            .and_then(|state| state.questions)
            .is_some_and(|questions| !questions.is_empty());
        peek.running || peek.queue > 0 || peek.approvals > 0 || asks
    });
    Ok(pool.busy(&session) || waiting)
}

fn publish_failure(pool: &dyn SessionPool, message: &str) {
    let error = ErrorEvent {
        code: "pull_request_failed".into(),
        message: redact(message).into_owned(),
        ..ErrorEvent::default()
    };
    pool.publish(Event::new("", EventKind::from(error)));
}

impl PullService {
    /// Must be called inside a tokio runtime.
    pub fn new(options: PullServiceOptions) -> Self {
        let project = options.project.clone();
        let listeners = Listeners::default();
        let changed = listeners.clone();
        let links = PullLinkStore::new(
            &project,
            Arc::new(move |links| changed.emit(&GitEvent::PullsChanged { links })),
        );
        let manager = SandboxManager::new(SandboxManagerOptions {
            project: project.clone(),
            trusted: Some(options.trusted.clone()),
            ..SandboxManagerOptions::default()
        });
        let registry = SandboxRegistry::new(project_paths(&project).flecten.join("sandboxes"));
        let inner = Arc::new_cyclic(|weak: &Weak<Inner>| {
            let (asking, sending) = (options.pool.clone(), options.pool.clone());
            let failing = options.pool.clone();
            let suppressing = weak.clone();
            let watch = PullWatch::new(PullWatchOptions {
                project,
                links: links.clone(),
                trusted: options.trusted.clone(),
                busy: Arc::new(move |session| Box::pin(busy(asking.clone(), session))),
                send: Arc::new(move |command| {
                    let run = sending.send(command);
                    Box::pin(async move { run.await.map(drop) })
                }),
                suppress_end: Arc::new(move |session, key| {
                    suppressing.upgrade().is_some_and(|inner| {
                        lock(&inner.chats).suppressed.iter().any(|(other, chat)| {
                            other == key && chat.as_deref().is_none_or(|chat| chat == session)
                        })
                    })
                }),
                error: Arc::new(move |error| publish_failure(&*failing, &error.message)),
            });
            Inner {
                options,
                links,
                manager,
                registry,
                lifetime: Abort::new(),
                chats: Mutex::default(),
                branch_pulls: Mutex::default(),
                listeners,
                watch,
                subscription: Mutex::default(),
            }
        });
        let weak = Arc::downgrade(&inner);
        let runtime = tokio::runtime::Handle::current();
        let subscription = inner.options.pool.subscribe(Arc::new(move |event| {
            if let Some(inner) = weak.upgrade() {
                Self(inner).note(event, &runtime);
            }
        }));
        *lock(&inner.subscription) = Some(subscription);
        Self(inner)
    }

    fn note(&self, event: &Event, runtime: &tokio::runtime::Handle) {
        self.0.watch.note(event);
        let Some(session) = event.session() else {
            return;
        };
        if !(self.0.options.trusted)() {
            return;
        }
        let leaf = match &event.kind {
            EventKind::WorkerEvent { event } | EventKind::SubagentEvent { event, .. } => {
                &event.kind
            }
            kind => kind,
        };
        match leaf {
            EventKind::ToolStarted { call } if DISCOVERY_TOOLS.contains(&call.name.as_str()) => {
                lock(&self.0.chats).used.insert(session.to_owned());
            }
            EventKind::SessionFinished { .. } => {
                if !lock(&self.0.chats).used.remove(session) {
                    return;
                }
                // The run may have opened or merged one with its own commands.
                self.recheck();
                let service = self.clone();
                let session = session.to_owned();
                runtime.spawn(async move {
                    if let Err(error) = service.discover(&session).await
                        && !service.0.lifetime.is_aborted()
                    {
                        publish_failure(&*service.0.options.pool, &error.message);
                    }
                });
            }
            _ => {}
        }
    }

    fn deleted(&self, session_id: &str) -> bool {
        lock(&self.0.chats).deleted.contains(session_id)
    }

    /// Stops with the service or with `signal`.
    fn signal(&self, signal: &Abort) -> Abort {
        Abort::any(&[signal.clone(), self.0.lifetime.clone()])
    }

    fn folder(&self, session_id: Option<&str>) -> PathBuf {
        let focused = || self.0.options.pool.focused();
        session_id
            .map(str::to_owned)
            .or_else(focused)
            .and_then(|id| self.0.manager.for_session(&id))
            .map_or_else(
                || self.0.options.project.clone(),
                |record| record.path.into(),
            )
    }

    async fn local(&self, path: &Path, signal: &Abort) -> Result<GitStatus> {
        let options = RunOptions::with_signal(signal);
        Ok(read_git_state(path, &options).await?.status)
    }

    pub(crate) async fn access(
        &self,
        remote: Option<&GitRemote>,
        has_remote: bool,
        cwd: &str,
        signal: Abort,
    ) -> Result<GitHubAccess> {
        let host = remote.map(|remote| remote.host.as_str());
        let cwd = remote.map(|_| Path::new(cwd));
        access(host, cwd, has_remote, &self.signal(&signal)).await
    }

    async fn repository(&self, status: &GitStatus, signal: &Abort) -> Result<GitHubRepo> {
        let remote = status.remote.as_ref();
        let kind = self
            .access(remote, status.has_remote, &status.cwd, signal.clone())
            .await?;
        let refused = |kind, message| Err(failure(kind, message));
        match (kind, remote) {
            (GitHubAccess::NoRemote, _) => {
                refused(FailureKind::Invalid, "This repository has no remote.")
            }
            (GitHubAccess::NoGh, _) => refused(
                FailureKind::Auth,
                "Install the GitHub CLI (gh) to use pull requests.",
            ),
            (GitHubAccess::SignedOut, _) => refused(
                FailureKind::Auth,
                "Sign in with gh auth login to use pull requests.",
            ),
            (GitHubAccess::Ready, Some(remote)) => Ok(GitHubRepo {
                cwd: status.cwd.clone().into(),
                host: remote.host.clone(),
                repo: remote.repo.clone(),
                head_repo: None,
            }),
            _ => refused(
                FailureKind::Invalid,
                "GitHub CLI access is unavailable for this remote.",
            ),
        }
    }

    async fn branch_pull(
        repo: &GitHubRepo,
        branch: &str,
        signal: &Abort,
        open_only: bool,
    ) -> Result<Option<Pull>> {
        let head = repo.head_repo.as_ref().unwrap_or(&repo.repo);
        let owner = head.split('/').next().unwrap_or_default();
        pull_of_branch(repo, branch, owner, signal, open_only).await
    }

    /// The pull request of the branch that is checked out, as the status already read it.
    pub(crate) async fn of_branch(&self, status: &GitStatus) -> Result<Option<Pull>> {
        let (Some(branch), Some(remote)) = (&status.branch, &status.remote) else {
            return Ok(None);
        };
        if branch.is_empty() || status.default_branch.as_ref() == Some(branch) {
            return Ok(None);
        }
        let args = ["rev-parse", "--verify", "--quiet", "HEAD"];
        let cwd = Path::new(&status.cwd);
        let head = run(Binary::Git, cwd, &args, &RunOptions::default()).await;
        let key = [&remote.host, &remote.repo, branch, head.stdout.trim_end()].join("\0");
        let cell = {
            let mut cache = lock(&self.0.branch_pulls);
            match cache.get(&key) {
                Some((at, cell)) if at.elapsed() < BRANCH_PULL_TTL => cell.clone(),
                _ => {
                    let cell = Lookup::default();
                    cache.shift_remove(&key);
                    cache.insert(key.clone(), (Instant::now(), cell.clone()));
                    if cache.len() > BRANCH_PULL_LIMIT {
                        cache.shift_remove_index(0);
                    }
                    cell
                }
            }
        };
        let pull = cell
            .get_or_try_init(|| async {
                let repo = self.repository(status, &self.0.lifetime).await?;
                Self::branch_pull(&repo, branch, &self.0.lifetime, false).await
            })
            .await
            .cloned();
        if pull.is_err() {
            // A failure is no answer: the next status asks again.
            let mut cache = lock(&self.0.branch_pulls);
            if cache
                .get(&key)
                .is_some_and(|(_, current)| Arc::ptr_eq(current, &cell))
            {
                cache.shift_remove(&key);
            }
        }
        pull
    }

    /// Drops what is remembered about pull requests: a Git action may have changed it.
    pub fn recheck(&self) {
        lock(&self.0.branch_pulls).clear();
    }

    /// Opens the pull request of the branch that is checked out in `input.cwd`.
    pub fn open(&self, input: OpenPullInput) -> BoxFuture<'static, Result<PullCreated>> {
        let service = self.clone();
        Box::pin(async move {
            let status = service.local(&input.cwd, &service.0.lifetime).await?;
            let Some(head) = status.branch.clone().filter(|branch| !branch.is_empty()) else {
                return Err(fl_base::Error::invalid(
                    "Switch to a branch before opening a pull request.",
                ));
            };
            let repo = service.repository(&status, &service.0.lifetime).await?;
            let options = OpenPullOptions {
                cwd: input.cwd,
                repo,
                head,
                base: input.base,
                title: input.title,
                body: input.body,
                draft: input.draft,
            };
            let created = open_pull(options, &service.0.lifetime).await;
            service.recheck();
            created
        })
    }

    pub fn link(&self, session_id: &str, pull: Pull) -> BoxFuture<'static, Result<()>> {
        self.recheck();
        if self.deleted(session_id) {
            return Box::pin(std::future::ready(Ok(())));
        }
        let linked = self.0.links.link(session_id, pull, false);
        Box::pin(async move { linked.await.map(drop) })
    }

    pub fn links(&self) -> BoxFuture<'static, Result<PullLinks>> {
        self.0.links.list()
    }

    /// Links what a finished run may have opened with its own commands.
    async fn discover(&self, session_id: &str) -> Result<()> {
        let inner = &self.0;
        if !(inner.options.trusted)() || self.deleted(session_id) {
            return Ok(());
        }
        let folder = self.folder(Some(session_id));
        let status = self.local(&folder, &inner.lifetime).await?;
        let (Some(branch), Some(default)) = (&status.branch, &status.default_branch) else {
            return Ok(());
        };
        if branch.is_empty() || branch == default || status.remote.is_none() {
            return Ok(());
        }
        let remote = status.remote.as_ref();
        let kind = self
            .access(remote, status.has_remote, &status.cwd, Abort::new())
            .await?;
        if kind != GitHubAccess::Ready {
            return Ok(());
        }
        let repo = self.repository(&status, &inner.lifetime).await?;
        let pull = Self::branch_pull(&repo, branch, &inner.lifetime, true).await?;
        if let Some(pull) = pull
            && (inner.options.trusted)()
            && !self.deleted(session_id)
        {
            self.recheck();
            inner.links.link(session_id, pull, true).await?;
        }
        Ok(())
    }

    pub fn request_stop(&self, session_id: &str, worker_only: bool) {
        self.0.watch.request_stop(session_id, worker_only);
    }

    /// Forgets a chat that was deleted; late results do not bring it back.
    pub fn forget(&self, session_id: &str) -> BoxFuture<'static, Result<()>> {
        {
            let mut chats = lock(&self.0.chats);
            chats.deleted.insert(session_id.to_owned());
            chats.used.remove(session_id);
        }
        let forgotten = self.0.links.forget(session_id);
        Box::pin(async move { forgotten.await.map(drop) })
    }

    pub fn subscribe(&self, listener: Arc<dyn Fn(&GitEvent) + Send + Sync>) -> Subscription {
        let listener: GitListener = listener;
        self.0.listeners.add(listener)
    }

    pub fn dispose(&self) -> BoxFuture<'static, ()> {
        let inner = self.0.clone();
        inner.lifetime.abort(fl_base::Error::new(
            codes::CANCELLED,
            "Operation cancelled.",
        ));
        lock(&inner.subscription).take();
        Box::pin(async move {
            inner.watch.dispose().await;
            inner.links.settled().await;
            inner.listeners.clear();
        })
    }
}
