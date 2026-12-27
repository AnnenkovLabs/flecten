//! Sandboxes of one project: a git worktree on its own branch with its own block of ports.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::paths::{home_dir, project_paths};
use fl_base::{BoxFuture, Error, Result};

use super::codes;
use super::git::{GitOptions, Repo, failed, git, must_git};
use super::model::{SandboxApply, SandboxFinish, SandboxManagerOptions, SandboxView};
use super::patch::{apply_patch, commit_worktree, merged_into, unapplied_patch};
use super::ports::release_ports;
use super::registry::{SandboxOwnerKind, SandboxRecord, SandboxRegistry, SandboxState};
use super::status::{WorktreeStatus, worktree_status};
use super::worktree::remove_worktree;

/// Keeps nothing in memory, so any number of managers may serve one project. A change goes to its
/// end also when its caller stops waiting.
///
/// Worktrees live outside the repository by default: one inside would be picked up by test runners,
/// bundlers and file watchers started from the project folder.
#[derive(Clone)]
pub struct SandboxManager {
    pub(super) project: PathBuf,
    pub(super) registry: SandboxRegistry,
    pub(super) ports: PathBuf,
    pub(super) root: Option<PathBuf>,
    pub(super) home: PathBuf,
    pub(super) trusted: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

impl SandboxManager {
    pub fn new(options: SandboxManagerOptions) -> Self {
        // Tests and CI move the worktrees and leases of the user.
        let home = fl_base::env::text("FLECTEN_SANDBOX_HOME")
            .map_or_else(|| home_dir().join(".flecten"), PathBuf::from);
        let state = project_paths(&options.project).flecten;
        Self {
            registry: SandboxRegistry::new(state.join("sandboxes")),
            ports: options.ports.unwrap_or_else(|| home.join("ports")),
            project: options.project,
            root: options.root,
            home,
            trusted: options.trusted,
        }
    }

    /// Runs a change on its own.
    pub(super) fn change<T: Send + 'static, F>(
        &self,
        work: impl FnOnce(Self) -> F,
    ) -> BoxFuture<'static, Result<T>>
    where
        F: Future<Output = Result<T>> + Send + 'static,
    {
        fl_base::task::detached("change of a sandbox", Box::pin(work(self.clone())))
    }

    /// Lets a chat go: the sandbox stays, and no chat works in it.
    pub fn release(&self, session_id: &str) -> Result<Option<SandboxRecord>> {
        let found = self.for_session(session_id);
        let Some(mut record) = found.or_else(|| self.lost(session_id)) else {
            return Ok(None);
        };
        record.owner.session_id = None;
        self.registry.save(&record)?;
        Ok(Some(record))
    }

    /// Ends the work in a sandbox. One that changed nothing disappears; otherwise everything in it
    /// is committed on its branch and it stays until someone removes it.
    pub fn finish(&self, id: &str, message: &str) -> BoxFuture<'static, Result<SandboxFinish>> {
        let (id, message) = (id.to_owned(), message.to_owned());
        self.change(|manager| async move {
            let mut record = manager.must(&id)?;
            let tree = record.tree();
            let before = worktree_status(&tree).await?;
            if before.dirty == 0 && before.commits == 0 && before.ignored == 0 {
                manager.drop_sandbox(&record, false).await?;
                return Ok(SandboxFinish::Removed);
            }
            if before.dirty > 0 {
                commit_worktree(&tree, &message).await?;
            }
            record.state = SandboxState::Finished;
            manager.registry.save(&record)?;
            release_ports(&manager.ports, record.port, &record.id);
            let status = worktree_status(&tree).await?;
            Ok(SandboxFinish::Kept {
                record: Box::new(record),
                status,
            })
        })
    }

    /// Brings the work of a sandbox into the working tree of the checkout as uncommitted changes,
    /// whole or not at all.
    pub fn apply(&self, id: &str) -> BoxFuture<'static, Result<SandboxApply>> {
        let id = id.to_owned();
        self.change(|manager| async move {
            let mut record = manager.must(&id)?;
            if record.external {
                return Err(failed(format!(
                    "{} is your own worktree: merge its branch {} instead.",
                    record.path, record.branch
                )));
            }
            let tree = record.tree();
            commit_worktree(&tree, &format!("flecten: sandbox {id}")).await?;
            let head = must_git(&tree.path, &["rev-parse", "HEAD"], GitOptions::default()).await?;
            let applied = record.applied_commit.as_deref();
            let patch = unapplied_patch(&repo_of(&record), &tree, applied).await?;
            if patch.is_empty() {
                return Ok(SandboxApply::NoChanges);
            }
            if let Some(detail) = apply_patch(&repo_of(&record), patch).await? {
                return Ok(SandboxApply::Conflict { detail });
            }
            record.applied = true;
            record.applied_commit = Some(head.text().trim().to_owned());
            manager.registry.save(&record)?;
            let files = worktree_status(&tree).await?.files;
            Ok(SandboxApply::Applied { files })
        })
    }

    /// Whether `remove` would take it without force: nothing in it exists only there.
    pub fn removable(&self, id: &str) -> BoxFuture<'_, Result<bool>> {
        let record = self.must(id);
        Box::pin(async move {
            let record = record?;
            Ok(match status(&record).await {
                Ok(Some(status)) => disposable(&record, &status).await,
                Ok(None) => true,
                Err(_) => false,
            })
        })
    }

    /// Removes a sandbox. Work that exists nowhere else needs `force`.
    pub fn remove(&self, id: &str, force: bool) -> BoxFuture<'static, Result<()>> {
        let id = id.to_owned();
        self.change(move |manager| async move {
            let record = manager.must(&id)?;
            let status = match status(&record).await {
                // The user does not care what is in it.
                Err(_) if force => None,
                status => status?,
            };
            if let Some(status) = &status
                && !force
                && !disposable(&record, status).await
            {
                return Err(Error::new(
                    codes::HAS_CHANGES,
                    format!(
                        "Sandbox {id} holds work that is nowhere else: {} commit(s) on {}, {} uncommitted path(s) and {} written file(s) that git ignores. Apply or merge it first, or remove it with force.",
                        status.commits, record.branch, status.dirty, status.ignored
                    ),
                ));
            }
            // Without the folder nobody can tell what the branch holds, so the branch stays.
            manager.drop_sandbox(&record, status.is_none() && !force).await
        })
    }

    /// Every sandbox, the oldest first.
    pub fn list(&self) -> BoxFuture<'_, Vec<SandboxView>> {
        Box::pin(async move {
            let mut views = Vec::new();
            for mut record in self.registry.list() {
                let status = status(&record).await.ok().flatten();
                if status.is_some() {
                    record.applied = still_applied(&record).await;
                }
                views.push(SandboxView { record, status });
            }
            views
        })
    }

    /// The sandbox a chat works in, when it has one and its folder still exists.
    pub fn for_session(&self, session_id: &str) -> Option<SandboxRecord> {
        self.registry.list().into_iter().find(|record| {
            record.owner.session_id.as_deref() == Some(session_id)
                && Path::new(&record.path).exists()
        })
    }

    /// The sandbox of a chat whose folder somebody deleted: that chat must not go on in the
    /// project by itself.
    pub fn lost(&self, session_id: &str) -> Option<SandboxRecord> {
        if self.for_session(session_id).is_some() {
            return None;
        }
        let owned = |record: &SandboxRecord| record.owner.session_id.as_deref() == Some(session_id);
        self.registry.list().into_iter().find(owned)
    }

    /// Forgets sandboxes whose folder is gone, for example deleted by hand, unless a chat still
    /// works in one. Branches stay. Returns how many there were.
    pub fn reconcile(&self) -> BoxFuture<'static, Result<usize>> {
        self.change(|manager| async move {
            let mut dropped = 0;
            for record in manager.registry.list() {
                let held = record.owner.kind == SandboxOwnerKind::Chat
                    && record.owner.session_id.is_some();
                if !held && !Path::new(&record.path).exists() {
                    let _ = manager.drop_sandbox(&record, true).await;
                    dropped += 1;
                }
            }
            Ok(dropped)
        })
    }

    fn must(&self, id: &str) -> Result<SandboxRecord> {
        self.registry
            .read(id)
            .ok_or_else(|| Error::new(codes::UNKNOWN_SANDBOX, format!("There is no sandbox {id}.")))
    }

    pub(super) async fn drop_sandbox(
        &self,
        record: &SandboxRecord,
        keep_branch: bool,
    ) -> Result<()> {
        if !record.external {
            let keep = keep_branch || record.keep_branch;
            remove_worktree(&repo_of(record), &record.tree(), keep).await?;
        }
        release_ports(&self.ports, record.port, &record.id);
        self.registry.delete(&record.id)
    }
}

/// Nothing when the folder is gone.
async fn status(record: &SandboxRecord) -> Result<Option<WorktreeStatus>> {
    let tree = record.tree();
    if !tree.path.exists() {
        return Ok(None);
    }
    worktree_status(&tree).await.map(Some)
}

/// Whether nothing is lost with it.
async fn disposable(record: &SandboxRecord, status: &WorktreeStatus) -> bool {
    // Forgetting a worktree the user made loses nothing of it.
    if record.external {
        return true;
    }
    status.dirty == 0
        // Neither a commit nor an applied patch holds these.
        && status.ignored == 0
        && (status.commits == 0
            || still_applied(record).await
            || merged_into(Path::new(&record.repo), &record.tree()).await)
}

/// Whether the checkout has every commit of the sandbox.
async fn still_applied(record: &SandboxRecord) -> bool {
    let Some(applied) = record.applied_commit.as_deref().filter(|_| record.applied) else {
        return false;
    };
    let args = ["rev-parse", "HEAD"];
    let head = git(Path::new(&record.path), &args, GitOptions::default()).await;
    head.ok && head.text().trim() == applied
}

fn repo_of(record: &SandboxRecord) -> Repo {
    Repo {
        top: PathBuf::from(&record.repo),
        common_dir: PathBuf::from(&record.common_dir),
    }
}
