//! Which repository on GitHub the pull requests of a checkout are in.

use fl_base::{Abort, Result};
use fl_git::github::{FailureKind, failure, parent_of};
use fl_ports::GitHubRepo;
use fl_proto_services::git::{GitHubAccess, GitStatus};

use super::{PullService, lock};

impl PullService {
    /// Where the pull requests of the checkout are.
    pub(super) async fn repository(
        &self,
        status: &GitStatus,
        signal: &Abort,
    ) -> Result<GitHubRepo> {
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
            (GitHubAccess::Ready, Some(remote)) => {
                let own = GitHubRepo {
                    cwd: status.cwd.clone().into(),
                    host: remote.host.clone(),
                    repo: remote.repo.clone(),
                    head_repo: None,
                };
                self.upstream_of(own, status.branch.as_deref(), signal)
                    .await
            }
            _ => refused(
                FailureKind::Invalid,
                "GitHub CLI access is unavailable for this remote.",
            ),
        }
    }

    /// A fork sends its pull requests to the repository it came from, as GitHub does, unless the
    /// fork itself already has an open one for the branch.
    async fn upstream_of(
        &self,
        own: GitHubRepo,
        branch: Option<&str>,
        signal: &Abort,
    ) -> Result<GitHubRepo> {
        let signal = self.signal(signal);
        let key = format!("{}/{}", own.host, own.repo);
        let cell = lock(&self.0.parents).entry(key).or_default().clone();
        // A parent that could not be learned leaves the remote's repository; the next call asks.
        let parent = cell.get_or_try_init(|| parent_of(&own, &signal)).await;
        let Ok(Some(parent)) = parent.cloned() else {
            return Ok(own);
        };
        if let Some(branch) = branch.filter(|branch| !branch.is_empty())
            && Self::branch_pull(&own, branch, &signal, true)
                .await?
                .is_some()
        {
            return Ok(own);
        }
        Ok(GitHubRepo {
            repo: parent,
            head_repo: Some(own.repo.clone()),
            ..own
        })
    }
}
