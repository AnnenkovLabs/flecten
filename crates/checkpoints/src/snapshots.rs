//! Workspace snapshots for shell checkpoints, independent of the user's git state. Each capture
//! asks git which files changed since the one before (stat cache of a private index) and hashes
//! only those, so the cost follows the change and not the size of the repository.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, KeyedSerializer, Result, task};
use futures_util::FutureExt;
use futures_util::future::Shared;
use tokio::time::{Instant, timeout_at};

use crate::shadow_git::ShadowGit;
use crate::snapshot_types::{CaptureRequest, Snapshot, SnapshotLimits, Unavailable};

/// Snapshots of one shadow repository take turns, whoever holds it.
static TURNS: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);

pub(crate) const CLEANUP: Duration = Duration::from_millis(1500);
pub(crate) const WORKSPACE_LIMIT: &str =
    "workspace exceeds shell snapshot limits; open a narrower project folder";
pub(crate) const TIME_LIMIT: &str = "file scan timed out";
const INDEXING: &str = "indexing workspace files";
pub(crate) const WRITE_FAILED: &str = "could not write snapshot";

#[derive(Default)]
pub(crate) struct State {
    pub tree: Option<String>,
    /// The index has changed since `tree` was written.
    pub dirty: bool,
    /// Counts the changes of the index.
    pub generation: u64,
    pub last: Option<Snapshot>,
    /// Shell steps under way. Forced files stay in the index until all have ended, or a step would
    /// see them disappear between its two snapshots and record a deletion.
    open: usize,
    pending: BTreeSet<String>,
    /// Repositories inside that are not snapshotted.
    pub too_large: HashSet<String>,
    /// Permissions of the files that not everyone may read: git does not keep them, and a deleted
    /// file must not come back open.
    pub private: HashMap<String, u32>,
}

impl State {
    pub fn index_changed(&mut self) {
        self.dirty = true;
        self.generation += 1;
    }
}

type Warm = Shared<BoxFuture<'static, Option<String>>>;

pub(crate) struct Inner {
    pub git: ShadowGit,
    pub limits: SnapshotLimits,
    state: Mutex<State>,
    ready: Mutex<Option<Warm>>,
}

impl Inner {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn key(&self) -> String {
        self.git.git_dir.to_string_lossy().into_owned()
    }
}

/// A shell step under way; dropping it ends the step.
pub(crate) struct Hold(Arc<Inner>);

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.state().open -= 1;
    }
}

/// The snapshots of one workspace. Clones share them.
#[derive(Clone)]
pub struct WorkspaceSnapshots(pub(crate) Arc<Inner>);

impl WorkspaceSnapshots {
    /// Snapshots of `work_tree`, kept in the git folder `state_dir`.
    pub fn new(work_tree: &Path, state_dir: &Path, limits: SnapshotLimits) -> Self {
        Self(Arc::new(Inner {
            git: ShadowGit::new(work_tree, state_dir),
            limits,
            state: Mutex::new(State {
                dirty: true,
                ..State::default()
            }),
            ready: Mutex::new(None),
        }))
    }

    /// Makes the next capture write its tree anew.
    pub fn mark_dirty(&self) {
        let mut state = self.0.state();
        state.dirty = true;
        state.last = None;
    }

    /// Starts the setup and first capture in the background, once; `None` when snapshots work. A
    /// setup that failed is tried again, unless the workspace is too large for any try.
    pub fn warm(&self) -> BoxFuture<'static, Option<String>> {
        let mut ready = self.0.ready.lock().unwrap_or_else(PoisonError::into_inner);
        let failed = ready.as_ref().and_then(Shared::peek).cloned().flatten();
        if failed.is_some_and(|reason| reason != WORKSPACE_LIMIT) {
            *ready = None;
        }
        let warm = ready.get_or_insert_with(|| {
            let inner = self.0.clone();
            let setup = Box::pin(async move { Ok(inner.setup().await) });
            let cleaned = self.0.clone();
            let queued = TURNS.run(&self.0.key(), "index workspace", setup, &Abort::new());
            let run = task::detached("warm snapshots", queued);
            let reason = async move {
                match run.await {
                    Ok(Ok(())) => {
                        let clean = async move { drop(cleaned.drop_old_objects().await) };
                        task::spawn("clean snapshots", Box::pin(clean));
                        None
                    }
                    Ok(Err(reason)) => Some(reason),
                    Err(error) => Some(error.message),
                }
            };
            reason.boxed().shared()
        });
        Box::pin(warm.clone())
    }

    /// The state of the workspace now.
    pub fn capture(
        &self,
        request: CaptureRequest,
    ) -> BoxFuture<'static, Result<Result<Snapshot, Unavailable>>> {
        let started = Instant::now();
        let this = self.clone();
        Box::pin(async move {
            let failure = |reason: &str| Unavailable {
                reason: reason.to_owned(),
                took_ms: started.elapsed().as_millis() as u64,
            };
            match timeout_at(request.deadline, this.warm()).await {
                Err(_) => return Ok(Err(failure(INDEXING))),
                Ok(Some(reason)) => return Ok(Err(failure(&reason))),
                Ok(None) => {}
            }
            let signal = Abort::timeout(request.deadline.saturating_duration_since(Instant::now()));
            let inner = this.0.clone();
            let stop = signal.clone();
            let work = Box::pin(async move {
                let taken = inner.take(&request, started).await?;
                // Nobody will release what a capture adds after its caller gave up.
                if stop.is_aborted()
                    && let Ok(snapshot) = &taken
                {
                    inner.force_remove(&snapshot.forced).await?;
                }
                Ok(taken)
            });
            match TURNS.run(&this.0.key(), "snapshot", work, &signal).await {
                Ok(Ok(snapshot)) => Ok(Ok(snapshot)),
                Ok(Err(reason)) => Ok(Err(failure(&reason))),
                Err(_) if signal.is_aborted() => Ok(Err(failure("snapshot timed out"))),
                Err(error) => Err(error),
            }
        })
    }

    /// Keeps `snapshot` for reuse, unless the index has changed since it was written.
    pub(crate) fn restore_cached(&self, snapshot: Snapshot) {
        let mut state = self.0.state();
        if snapshot.forced.is_empty() && snapshot.generation == state.generation {
            state.last = Some(snapshot);
            state.dirty = false;
        }
    }

    pub(crate) fn hold(&self) -> Hold {
        self.0.state().open += 1;
        Hold(self.0.clone())
    }

    /// Ends a step and drops the ignored files that steps added, once no step is left.
    pub(crate) fn release(
        &self,
        hold: Hold,
        snapshot: &Snapshot,
        deadline: Instant,
    ) -> BoxFuture<'static, Result<()>> {
        self.0
            .state()
            .pending
            .extend(snapshot.forced.iter().cloned());
        drop(hold);
        let paths: Vec<String> = {
            let mut state = self.0.state();
            if state.open > 0 {
                return Box::pin(std::future::ready(Ok(())));
            }
            std::mem::take(&mut state.pending).into_iter().collect()
        };
        if paths.is_empty() {
            return Box::pin(std::future::ready(Ok(())));
        }
        let inner = self.0.clone();
        let work = Box::pin(async move { inner.force_remove(&paths).await });
        let signal = Abort::timeout(deadline.saturating_duration_since(Instant::now()));
        TURNS.run(&self.0.key(), "release snapshot", work, &signal)
    }

    /// The first path under `paths` that no snapshot covers: a file over the limit or a repository
    /// inside that is too large.
    pub(crate) async fn unsaved(
        &self,
        paths: &[String],
        deadline: Instant,
    ) -> Result<Option<String>> {
        let signal = Abort::timeout(deadline.saturating_duration_since(Instant::now()));
        let inner = self.0.clone();
        // What is too large never enters the index, so git lists it as new each time.
        let work = Box::pin(async move { inner.scan(deadline, false).await });
        let scan = TURNS
            .run(&self.0.key(), "list unsaved", work, &signal)
            .await;
        let listed = match scan {
            Err(error) if !signal.is_aborted() => return Err(error),
            Ok(Ok(listed)) => listed,
            // The capture before the command meets the same limit and says so.
            _ => return Ok(None),
        };
        let within = |path: &str, folder: &str| {
            let folder = folder.trim_end_matches('/');
            folder.is_empty()
                || folder == "."
                || path
                    .strip_prefix(folder)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        Ok(listed.into_iter().find(|found| {
            let touched = paths
                .iter()
                .any(|path| within(found, path) || (found.ends_with('/') && within(path, found)));
            let size = || fs::symlink_metadata(self.0.git.work_tree.join(found));
            touched
                && (found.ends_with('/')
                    || size().is_ok_and(|info| {
                        info.is_file() && info.len() > self.0.limits.max_file_bytes
                    }))
        }))
    }

    /// Ignored files under workspace-relative paths, up to `limit`; the flag says that there may
    /// be more, because git did not finish.
    pub(crate) async fn ignored_files(
        &self,
        paths: &[String],
        limit: usize,
        deadline: Instant,
    ) -> Result<(Vec<String>, bool)> {
        let signal = Abort::timeout(deadline.saturating_duration_since(Instant::now()));
        let (inner, paths) = (self.0.clone(), paths.to_vec());
        let work = Box::pin(async move { inner.ignored_under(&paths, deadline, limit).await });
        match TURNS
            .run(&self.0.key(), "list ignored", work, &signal)
            .await
        {
            Err(_) if signal.is_aborted() => Ok((Vec::new(), true)),
            listed => listed,
        }
    }
}
