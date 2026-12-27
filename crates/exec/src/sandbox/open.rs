//! How a worktree becomes a sandbox: cut anew or taken over from the user.

use std::path::{Path, PathBuf};
use std::time::Duration;

use fl_base::paths::resolve_from;
use fl_base::time::now_ms;
use fl_base::{BoxFuture, Error, Result};

use super::codes;
use super::git::{GitOptions, LocatedRepo, Repo, git, locate_repo, must_git};
use super::include::copy_included;
use super::manager::SandboxManager;
use super::model::{NewSandbox, SandboxCreated, sandbox_environment};
use super::ports::{lease_ports, release_ports};
use super::registry::{SandboxOwner, SandboxRecord, SandboxState, is_sandbox_id, new_sandbox_id};
use super::setup::{load_sandbox_config, run_setup};
use super::worktree::{
    NewWorktree, Worktree, comparable, create_worktree, ensure_excluded, list_checkouts,
};

impl SandboxManager {
    /// Cuts a sandbox from the commit the checkout is on, or from `base`.
    pub fn create(&self, new: NewSandbox) -> BoxFuture<'static, Result<SandboxCreated>> {
        self.change(|manager| async move { manager.make(new).await })
    }

    async fn make(&self, new: NewSandbox) -> Result<SandboxCreated> {
        let id = new.id.unwrap_or_else(new_sandbox_id);
        if !is_sandbox_id(&id) {
            return Err(Error::invalid(format!("{id} is not an id of a sandbox")));
        }
        let located = locate_repo(&self.project).await?;
        let port = lease_ports(&self.ports, &id).await?;
        let worktree = NewWorktree {
            id: id.clone(),
            root: self.root_for(&located.repo.top),
            base: new.base,
            branch: new.branch,
            config: new.config,
        };
        let created = match create_worktree(&located, worktree).await {
            Ok(created) => created,
            Err(error) => {
                release_ports(&self.ports, port, &id);
                return Err(error);
            }
        };
        let mut record = SandboxRecord {
            keep_branch: new.keep_branch,
            ..record(id, &created.tree, &located.repo, port, new.owner)
        };
        match self.prepare(&located.repo.top, &mut record).await {
            Ok(copied) => Ok(SandboxCreated { record, copied }),
            Err(error) => {
                // Nothing of value is in a sandbox that never became usable.
                record.keep_branch = created.existed;
                let _ = self.drop_sandbox(&record, false).await;
                Err(error)
            }
        }
    }

    async fn prepare(&self, top: &Path, record: &mut SandboxRecord) -> Result<usize> {
        self.registry.save(record)?;
        let folder = PathBuf::from(&record.path);
        let folder = folder.as_path();
        let (copied, left_out) = copy_included(top, folder).await?;
        if left_out > 0 {
            record.left_out = left_out;
            self.registry.save(record)?;
        }
        if !self.trusted.as_ref().is_some_and(|trusted| trusted()) {
            return Ok(copied);
        }
        let Some(config) = load_sandbox_config(top)? else {
            return Ok(copied);
        };
        let limit = Duration::from_secs(config.setup_timeout_seconds);
        let env = sandbox_environment(record);
        let result = run_setup(&config.setup, folder, &env, limit).await;
        if result.ok {
            return Ok(copied);
        }
        let output = if result.output.is_empty() {
            "no output"
        } else {
            &result.output
        };
        Err(Error::new(
            codes::SETUP_FAILED,
            format!("Sandbox setup failed at \"{}\": {output}", result.command),
        ))
    }

    /// Takes a worktree of the repository into the sandboxes, so that a chat can work in it. One
    /// that the user made stays theirs: nothing of it is ever removed or committed here.
    pub fn adopt(
        &self,
        owner: SandboxOwner,
        path: &str,
    ) -> BoxFuture<'static, Result<SandboxRecord>> {
        let path = path.to_owned();
        self.change(|manager| async move { manager.take_in(owner, &path).await })
    }

    async fn take_in(&self, owner: SandboxOwner, path: &str) -> Result<SandboxRecord> {
        let unknown = |message| Error::new(codes::UNKNOWN_SANDBOX, message);
        let LocatedRepo { repo, .. } = locate_repo(&self.project).await?;
        let wanted = comparable(&resolve_from(&self.project, Path::new(path)));
        let checkouts = list_checkouts(&repo.top).await;
        let found = checkouts
            .into_iter()
            .map(|checkout| checkout.path)
            .rfind(|path| comparable(path) == wanted && path.exists());
        let Some(found) = found else {
            return Err(unknown(format!(
                "{path} is not a worktree of this repository. worktree_list shows them."
            )));
        };
        if wanted == comparable(&repo.top) {
            return Err(unknown(format!("{path} is the project folder itself.")));
        }
        let records = self.registry.list();
        let known = records
            .into_iter()
            .find(|record| comparable(Path::new(&record.path)) == wanted);
        if let Some(record) = known {
            let holder = &record.owner.session_id;
            if holder.is_some() && *holder != owner.session_id {
                let found = found.display();
                let message = format!("Another chat works in {found}.");
                return Err(Error::new(codes::HAS_CHANGES, message));
            }
            let bound = SandboxRecord { owner, ..record };
            self.registry.save(&bound)?;
            return Ok(bound);
        }
        ensure_excluded(&repo.common_dir)?;
        let head = must_git(&found, &["rev-parse", "HEAD"], GitOptions::default()).await?;
        let args = ["symbolic-ref", "--short", "--quiet", "HEAD"];
        let branch = git(&found, &args, GitOptions::default()).await.text();
        let branch = if branch.trim().is_empty() {
            "HEAD"
        } else {
            branch.trim()
        };
        let tree = Worktree {
            path: found,
            branch: branch.to_owned(),
            base: head.text().trim().to_owned(),
        };
        let id = new_sandbox_id();
        let port = lease_ports(&self.ports, &id).await?;
        let record = SandboxRecord {
            external: true,
            ..record(id, &tree, &repo, port, owner)
        };
        self.registry.save(&record)?;
        Ok(record)
    }

    fn root_for(&self, top: &Path) -> PathBuf {
        if let Some(root) = &self.root {
            return root.clone();
        }
        let key = fl_base::hash::stable_id(&top.to_string_lossy(), 8);
        let name = top.file_name().unwrap_or_default().to_string_lossy();
        self.home.join("worktrees").join(format!("{name}-{key}"))
    }
}

fn record(
    id: String,
    tree: &Worktree,
    repo: &Repo,
    port: u16,
    owner: SandboxOwner,
) -> SandboxRecord {
    let text = |path: &Path| path.to_string_lossy().into_owned();
    SandboxRecord {
        id,
        path: text(&tree.path),
        branch: tree.branch.clone(),
        base: tree.base.clone(),
        repo: text(&repo.top),
        common_dir: text(&repo.common_dir),
        port,
        created_at: now_ms(),
        owner,
        state: SandboxState::Active,
        applied: false,
        applied_commit: None,
        external: false,
        keep_branch: false,
        left_out: 0,
    }
}
