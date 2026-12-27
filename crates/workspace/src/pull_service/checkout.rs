//! Checking a pull request out, into the folder of the chat or a worktree of its own.

use std::path::Path;

use fl_base::paths::canonical_path;
use fl_base::{Abort, BoxFuture, Error, Result, hash};
use fl_exec::sandbox::{
    NewSandbox, SandboxCreated, SandboxManager, SandboxManagerOptions, SandboxOwner,
    SandboxOwnerKind,
};
use fl_git::git::{Binary, PUSH_TIMEOUT, RunOptions, git_error, must_git, run};
use fl_git::github::read_pull;
use fl_ports::GitHubRepo;
use fl_proto_services::git::{GitStatus, Pull};
use serde_json::{Value, json};

use super::PullService;

fn answer(status: GitStatus) -> Result<Value> {
    serde_json::to_value(status).map_err(|error| Error::internal(error.to_string()))
}

impl PullService {
    async fn gh_checkout(
        &self,
        cwd: &Path,
        repo: &GitHubRepo,
        number: u64,
        extra: &[&str],
    ) -> Result<()> {
        let number = number.to_string();
        let name = format!("{}/{}", repo.host, repo.repo);
        let mut args = vec!["pr", "checkout", &number, "--repo", &name];
        args.extend_from_slice(extra);
        let slow = RunOptions::with_signal(&self.0.lifetime).timeout(PUSH_TIMEOUT);
        let result = run(Binary::Gh, cwd, &args, &slow).await;
        if !result.ok {
            return Err(git_error(&result));
        }
        (self.0.options.git_changed)(cwd.to_owned());
        Ok(())
    }

    async fn checkout_here(
        &self,
        path: &Path,
        repo: &GitHubRepo,
        number: u64,
        session_id: Option<String>,
    ) -> Result<Value> {
        // A task that runs in the folder would go on writing into the branch of the pull request.
        let wanted = canonical_path(path)?;
        let pool = &self.0.options.pool;
        let busy = pool.activity().into_iter().any(|entry| {
            let folder = self.folder(Some(&entry.session_id));
            entry.peek.running && canonical_path(&folder).is_ok_and(|folder| folder == wanted)
        });
        if busy {
            return Err(Error::invalid(
                "Wait for the running task to finish, then check out the pull request.",
            ));
        }
        let args = ["status", "--porcelain=v1", "-z", "--untracked-files=no"];
        let options = RunOptions::with_signal(&self.0.lifetime);
        if !must_git(path, &args, &options).await?.is_empty() {
            return Err(Error::invalid("Commit or set aside your changes first."));
        }
        self.gh_checkout(path, repo, number, &[]).await?;
        let session = session_id.or_else(|| self.0.options.pool.focused());
        let status = (self.0.options.git_status)(session).await?;
        Ok(json!({ "gitStatus": answer(status)? }))
    }

    async fn prepare(
        &self,
        created: &SandboxCreated,
        repo: &GitHubRepo,
        pull: Pull,
        remote: &str,
        id: &str,
    ) -> Result<Value> {
        let folder = Path::new(&created.record.path);
        let branch = ["--branch", created.record.branch.as_str(), "--force"];
        self.gh_checkout(folder, repo, pull.number, &branch).await?;
        let options = RunOptions::with_signal(&self.0.lifetime);
        let slow = options.clone().timeout(PUSH_TIMEOUT);
        // The branch has a name of its own here; this says that pushes still go to the pull request.
        let key = |name: &str| format!("branch.{}.{name}", created.record.branch);
        let from = must_git(folder, &["config", "--get", &key("remote")], &options).await?;
        let push = ["config", &key("pushRemote"), fl_base::strings::trim(&from)];
        must_git(folder, &push, &options).await?;
        // The base of a pull request in the parent of a fork is not on the fork's remote.
        let (source, refspec, base_ref) = if repo.head_repo.is_some() {
            let url = format!("https://{}/{}.git", repo.host, repo.repo);
            let branch = format!("refs/heads/{}", pull.base);
            (url, branch, "FETCH_HEAD".to_owned())
        } else {
            let tracked = format!("refs/remotes/{remote}/{}", pull.base);
            let refspec = format!("+refs/heads/{}:{tracked}", pull.base);
            (remote.to_owned(), refspec, tracked)
        };
        let fetch = ["fetch", "--no-tags", "--", &source, &refspec];
        must_git(folder, &fetch, &slow).await?;
        let merge_base = ["merge-base", "HEAD", &base_ref];
        let base = must_git(folder, &merge_base, &options).await?;
        let mut record = created.record.clone();
        record.base = fl_base::strings::trim(&base).to_owned();
        self.0.registry.save(&record)?;
        let status = (self.0.options.git_status)(Some(id.to_owned())).await?;
        self.link(id, pull).await?;
        Ok(json!({ "sessionId": id, "gitStatus": answer(status)? }))
    }

    async fn checkout_aside(&self, repo: &GitHubRepo, number: u64, remote: &str) -> Result<Value> {
        // No timer over the whole: a new worktree may run its setup for half an hour.
        let signal = &self.0.lifetime;
        let pull = read_pull(repo, number, signal).await?.pull;
        let id = format!("s_{}", hash::uuid());
        let manager = SandboxManager::new(SandboxManagerOptions {
            project: self.0.options.project.clone(),
            root: (self.0.options.sandbox_root)(),
            trusted: Some(self.0.options.trusted.clone()),
            ..SandboxManagerOptions::default()
        });
        let owner = SandboxOwner {
            kind: SandboxOwnerKind::Chat,
            label: format!("PR #{number}"),
            session_id: Some(id.clone()),
        };
        let created = manager.create(NewSandbox::new(owner)).await?;
        let done = self.prepare(&created, repo, pull, remote, &id).await;
        if done.is_err() {
            // The failure of the checkout is the one to report.
            let _ = self.0.manager.remove(&created.record.id, true).await;
        }
        done
    }

    /// The `pulls.checkout` command: `{gitStatus}`, or `{sessionId, gitStatus}` for a worktree.
    pub fn checkout(
        &self,
        number: u64,
        session_id: Option<String>,
        worktree: bool,
    ) -> BoxFuture<'static, Result<Value>> {
        let service = self.clone();
        fl_base::task::detached(
            "checkout of a pull request",
            Box::pin(async move {
                let signal = Abort::new();
                let path = service.folder(session_id.as_deref());
                let status = service.local(&path, &signal).await?;
                let repo = service.repository(&status, &signal).await?;
                if !worktree {
                    return service
                        .checkout_here(&path, &repo, number, session_id)
                        .await;
                }
                let remote = status.remote.map(|remote| remote.name).unwrap_or_default();
                service.checkout_aside(&repo, number, &remote).await
            }),
        )
    }
}
