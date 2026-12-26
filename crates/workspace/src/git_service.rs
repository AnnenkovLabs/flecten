//! Source control of the project and of the worktrees of its chats.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use fl_base::paths::{canonical_path, project_paths};
use fl_base::task::TaskScope;
use fl_base::{Abort, BoxFuture, Error, Result};
use fl_exec::sandbox::{SandboxManager, SandboxManagerOptions, SandboxRecord, SandboxRegistry};
use fl_git::git::{
    ActionDeps, Binary, GitWatch, RunOptions, SandboxBranch, current_branch, git_dirs,
    list_branches, read_git, run, run_git_action, selected_remote, switch_branch, watch_git,
};
use fl_ports::{SessionPool, Subscription, TextGenerator};
use fl_proto_services::git::{
    GitAction, GitBranch, GitEvent, GitHubAccess, GitResult, GitRun, GitSandbox, GitStatus, Pull,
};
use indexmap::IndexMap;
use tokio::sync::{OnceCell, oneshot};

use crate::listeners::{GitListener, Listeners};
use crate::pull_service::{PullService, PullServiceOptions};

const MAX_WATCHES: usize = 8;
const FETCH_INTERVAL: Duration = Duration::from_secs(45);

/// What source control and pull requests need from the rest of the runtime.
pub struct GitServiceOptions {
    pub project: PathBuf,
    pub pool: Arc<dyn SessionPool>,
    pub trusted: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The `sandboxes.root` setting as it is now.
    pub sandbox_root: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    pub generate: Arc<dyn TextGenerator>,
}

/// Whether the project has a remote; only such a one spends context on the `github` tool.
/// ponytail: read once at startup, a remote added later counts after a restart.
pub fn has_remote(project: PathBuf) -> BoxFuture<'static, bool> {
    Box::pin(async move {
        selected_remote(&project, None, &RunOptions::default())
            .await
            .is_ok_and(|found| found.has_remote)
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

type Shared<T> = Arc<OnceCell<T>>;

struct Inner {
    project: PathBuf,
    pool: Arc<dyn SessionPool>,
    pulls: PullService,
    generate: Arc<dyn TextGenerator>,
    manager: SandboxManager,
    registry: SandboxRegistry,
    listeners: Listeners,
    /// In the order they were started.
    watches: Mutex<IndexMap<PathBuf, GitWatch>>,
    actions: Mutex<HashMap<String, Abort>>,
    /// When the remote of a repository, by its common folder, was last fetched.
    fetched: Mutex<HashMap<PathBuf, (Instant, Shared<()>)>>,
    reading: Mutex<HashMap<PathBuf, Shared<GitStatus>>>,
    scope: TaskScope,
    subscription: Mutex<Option<Subscription>>,
}

/// Cloning shares the service.
#[derive(Clone)]
pub struct GitService(Arc<Inner>);

/// Builds Git and the pull requests of the project: each asks the other for what it knows.
/// Must be called inside a tokio runtime.
pub fn git_runtime(options: GitServiceOptions) -> (GitService, PullService) {
    let GitServiceOptions {
        project,
        pool,
        trusted,
        sandbox_root,
        generate,
    } = options;
    let git: Arc<OnceLock<Weak<Inner>>> = Arc::default();
    let service = |git: &OnceLock<Weak<Inner>>| git.get().and_then(Weak::upgrade).map(GitService);
    let (for_status, for_changes) = (git.clone(), git.clone());
    let pulls = PullService::new(PullServiceOptions {
        project: project.clone(),
        pool: pool.clone(),
        trusted,
        sandbox_root,
        git_status: Arc::new(move |session| match service(&for_status) {
            Some(git) => git.status(session, false),
            None => Box::pin(async { Err(Error::cancelled()) }),
        }),
        git_changed: Arc::new(move |cwd| {
            if let Some(git) = service(&for_changes) {
                git.changed(&cwd);
            }
        }),
    });
    let manager = SandboxManager::new(SandboxManagerOptions {
        project: project.clone(),
        ..SandboxManagerOptions::default()
    });
    let registry = SandboxRegistry::new(project_paths(&project).flecten.join("sandboxes"));
    let inner = Arc::new(Inner {
        project,
        pool,
        pulls: pulls.clone(),
        generate,
        manager,
        registry,
        listeners: Listeners::default(),
        watches: Mutex::default(),
        actions: Mutex::default(),
        fetched: Mutex::default(),
        reading: Mutex::default(),
        scope: TaskScope::new(&Abort::new()),
        subscription: Mutex::default(),
    });
    let _ = git.set(Arc::downgrade(&inner));
    let weak = Arc::downgrade(&inner);
    let runtime = tokio::runtime::Handle::current();
    let subscription = inner.pool.subscribe(Arc::new(move |event| {
        if event.name() != "session.finished" {
            return;
        }
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let session = event.session().map(str::to_owned);
        // The listener must return at once; finding the folder reads files.
        runtime.spawn(async move {
            let cwd = inner.folder_of(session.as_deref());
            inner.changed(&cwd);
        });
    }));
    *lock(&inner.subscription) = Some(subscription);
    (GitService(inner), pulls)
}

impl Inner {
    fn sandbox(&self, session_id: Option<&str>) -> Option<SandboxRecord> {
        session_id.and_then(|id| self.manager.for_session(id))
    }

    fn folder_of(&self, session_id: Option<&str>) -> PathBuf {
        self.sandbox(session_id)
            .map_or_else(|| self.project.clone(), |record| record.path.into())
    }

    fn changed(&self, cwd: &Path) {
        // A read that started before the change must not answer a call made after it.
        lock(&self.reading).remove(cwd);
        self.listeners.emit(&GitEvent::Changed {
            cwd: cwd.to_string_lossy().into_owned(),
        });
    }

    fn watch(self: &Arc<Self>, cwd: &Path) {
        let mut watches = lock(&self.watches);
        if watches.contains_key(cwd) || self.scope.abort().is_aborted() {
            return;
        }
        let weak = Arc::downgrade(self);
        let folder = cwd.to_owned();
        let watch = watch_git(
            cwd.to_owned(),
            Box::new(move || {
                if let Some(inner) = weak.upgrade() {
                    inner.changed(&folder);
                }
            }),
        );
        watches.insert(cwd.to_owned(), watch);
        if watches.len() > MAX_WATCHES {
            watches.shift_remove_index(0);
        }
    }

    async fn fetch_remote(&self, cwd: &Path) -> Result<()> {
        let options = RunOptions::with_signal(self.scope.abort());
        let Some(dirs) = git_dirs(cwd, &options).await else {
            return Ok(());
        };
        let cell = {
            let mut fetched = lock(&self.fetched);
            match fetched.get(&dirs.common) {
                Some((at, cell)) if at.elapsed() < FETCH_INTERVAL => cell.clone(),
                _ => {
                    let cell = Shared::<()>::default();
                    fetched.insert(dirs.common, (Instant::now(), cell.clone()));
                    cell
                }
            }
        };
        cell.get_or_try_init(|| async {
            let branch = current_branch(cwd, &options).await;
            let found = selected_remote(cwd, branch.as_deref(), &options).await?;
            if let Some(remote) = found.remote {
                let args = ["fetch", "--quiet", "--no-tags", "--", &remote];
                run(Binary::Git, cwd, &args, &options).await;
                lock(&self.reading).remove(cwd);
            }
            Ok::<_, Error>(())
        })
        .await?;
        Ok(())
    }

    /// Status calls made at the same moment for one folder share one read.
    async fn read(&self, cwd: &Path) -> Result<GitStatus> {
        let cell = lock(&self.reading)
            .entry(cwd.to_owned())
            .or_default()
            .clone();
        let status = cell.get_or_try_init(|| read_git(cwd)).await.cloned();
        let mut reading = lock(&self.reading);
        if reading
            .get(cwd)
            .is_some_and(|current| Arc::ptr_eq(current, &cell))
        {
            reading.remove(cwd);
        }
        status
    }

    async fn decorate(
        self: &Arc<Self>,
        mut local: GitStatus,
        sandbox: Option<SandboxRecord>,
        pull: Option<Pull>,
    ) -> Result<GitStatus> {
        if local.repository {
            self.watch(Path::new(&local.cwd));
        }
        let remote = local.remote.as_ref();
        let access = self
            .pulls
            .access(remote, local.has_remote, &local.cwd, Abort::new())
            .await?;
        let has_branch = local
            .branch
            .as_ref()
            .is_some_and(|branch| !branch.is_empty());
        local.pull = match pull {
            Some(pull) => Some(pull),
            None if access == GitHubAccess::Ready && has_branch => {
                self.pulls.of_branch(&local).await.ok().flatten()
            }
            None => None,
        };
        local.access = access;
        local.sandbox = sandbox.map(|record| GitSandbox {
            id: record.id,
            path: record.path,
        });
        Ok(local)
    }

    async fn status(self: Arc<Self>, session_id: Option<String>, fetch: bool) -> Result<GitStatus> {
        let sandbox = self.sandbox(session_id.as_deref());
        let cwd = sandbox
            .as_ref()
            .map_or_else(|| self.project.clone(), |record| record.path.clone().into());
        if fetch {
            // Offline is no reason to show nothing.
            let _ = self.fetch_remote(&cwd).await;
        }
        let local = self.read(&cwd).await?;
        self.decorate(local, sandbox, None).await
    }

    async fn act(self: Arc<Self>, request: GitRun, signal: Abort) -> Result<GitResult> {
        let GitRun::Run {
            action_id,
            session_id,
            action,
            ..
        } = &request;
        let action_id = action_id.clone();
        let session_id = session_id.clone();
        let sandbox = match action {
            GitAction::Init => None,
            _ => self.sandbox(session_id.as_deref()),
        };
        let cwd = sandbox
            .as_ref()
            .map_or_else(|| self.project.clone(), |record| record.path.clone().into());
        let generator = self.generate.clone();
        let chat = session_id.clone();
        let listeners = self.listeners.clone();
        let pulls = self.pulls.clone();
        let branch_record = sandbox.as_ref().map(|record| {
            let registry = self.registry.clone();
            let id = record.id.clone();
            SandboxBranch {
                id: record.id.clone(),
                rename: Arc::new(move |branch| {
                    let saved = match registry.read(&id) {
                        Some(mut record) => {
                            record.branch = branch;
                            registry.save(&record)
                        }
                        None => Ok(()),
                    };
                    Box::pin(std::future::ready(saved))
                }),
            }
        });
        let deps = ActionDeps {
            cwd: cwd.clone(),
            signal,
            progress: Arc::new(move |step, line| {
                listeners.emit(&GitEvent::Progress {
                    action_id: action_id.clone(),
                    step,
                    line,
                });
            }),
            generate: Arc::new(move |system, content, signal| {
                generator.generate(&system, &content, chat.as_deref(), signal)
            }),
            open_pull: Arc::new(move |input| pulls.open(input)),
            sandbox: branch_record,
        };
        let done = self.finish_action(request, deps, session_id, sandbox).await;
        self.changed(&cwd);
        done
    }

    async fn finish_action(
        self: &Arc<Self>,
        request: GitRun,
        deps: ActionDeps,
        session_id: Option<String>,
        sandbox: Option<SandboxRecord>,
    ) -> Result<GitResult> {
        let result = run_git_action(request, deps).await;
        self.pulls.recheck();
        let mut result = result?;
        if let (Some(session), Some(pull)) = (&session_id, &result.pull) {
            let number = pull.number;
            self.pulls
                .link(session, pull.clone())
                .await
                .map_err(|error| {
                    let message = format!(
                        "Pull request #{number} is open. Linking it to the chat failed: {}",
                        error.message
                    );
                    Error::new(error.code, message)
                })?;
        }
        let pull = result.pull.clone();
        result.status = self.decorate(result.status, sandbox, pull).await?;
        Ok(result)
    }
}

impl GitService {
    pub fn status(
        &self,
        session_id: Option<String>,
        fetch: bool,
    ) -> BoxFuture<'static, Result<GitStatus>> {
        Box::pin(self.0.clone().status(session_id, fetch))
    }

    /// Runs a `git.run` to its end, also when nobody waits for it.
    pub fn run(&self, request: GitRun) -> BoxFuture<'static, Result<GitResult>> {
        let inner = &self.0;
        let GitRun::Run { action_id, .. } = &request;
        let action_id = action_id.clone();
        let signal = Abort::new();
        {
            if inner.scope.abort().is_aborted() {
                return Box::pin(async { Err(Error::cancelled()) });
            }
            let mut actions = lock(&inner.actions);
            if actions.contains_key(&action_id) {
                return Box::pin(async {
                    Err(Error::invalid("This git action is already running."))
                });
            }
            actions.insert(action_id.clone(), signal.clone());
        }
        let (send, receive) = oneshot::channel();
        let task = inner.clone();
        inner.scope.spawn(
            "git action",
            Box::pin(async move {
                let result = task.clone().act(request, signal).await;
                lock(&task.actions).remove(&action_id);
                let _ = send.send(result);
            }),
        );
        Box::pin(async move { receive.await.unwrap_or_else(|_| Err(Error::cancelled())) })
    }

    pub fn cancel(&self, action_id: &str) {
        if let Some(signal) = lock(&self.0.actions).get(action_id) {
            signal.cancel();
        }
    }

    pub fn branches(
        &self,
        session_id: Option<String>,
    ) -> BoxFuture<'static, Result<Vec<GitBranch>>> {
        let cwd = self.0.folder_of(session_id.as_deref());
        Box::pin(async move { list_branches(&cwd).await })
    }

    /// Switches the checkout, unless a task works in it.
    pub fn switch(
        &self,
        session_id: Option<String>,
        name: String,
        create: bool,
    ) -> BoxFuture<'static, Result<GitStatus>> {
        let inner = self.0.clone();
        Box::pin(async move {
            let cwd = inner.folder_of(session_id.as_deref());
            let idle = async {
                let wanted = canonical_path(&cwd)?;
                let busy: HashSet<PathBuf> = inner
                    .pool
                    .activity()
                    .into_iter()
                    .filter(|entry| entry.peek.running)
                    .map(|entry| inner.folder_of(Some(&entry.session_id)))
                    .filter_map(|folder| canonical_path(&folder).ok())
                    .collect();
                if busy.contains(&wanted) {
                    return Err(Error::invalid(
                        "Wait for the running task to finish, then switch the branch.",
                    ));
                }
                Ok(())
            };
            switch_branch(&cwd, &name, create, Some(Box::pin(idle))).await?;
            inner.changed(&cwd);
            inner.status(session_id, false).await
        })
    }

    /// The folder a chat works in.
    pub fn folder(&self, session_id: Option<&str>) -> PathBuf {
        self.0.folder_of(session_id)
    }

    pub fn changed(&self, cwd: &Path) {
        self.0.changed(cwd);
    }

    pub fn subscribe(&self, listener: Arc<dyn Fn(&GitEvent) + Send + Sync>) -> Subscription {
        let listener: GitListener = listener;
        self.0.listeners.add(listener)
    }

    pub fn dispose(&self) -> BoxFuture<'static, ()> {
        let inner = self.0.clone();
        for signal in lock(&inner.actions).values() {
            signal.cancel();
        }
        lock(&inner.subscription).take();
        lock(&inner.watches).clear();
        inner.listeners.clear();
        inner.scope.dispose(Duration::from_secs(5))
    }
}
