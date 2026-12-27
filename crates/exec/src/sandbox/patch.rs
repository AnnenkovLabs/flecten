//! How the work of a sandbox leaves it: as commits on its branch and as one patch.

use std::path::Path;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};

use super::git::{GitOptions, Repo, git, must_git, repositories, tail};
use super::worktree::Worktree;

/// Longest the staging or the commit of a sandbox may take: a large tree needs minutes.
const COMMIT_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Commits everything in the sandbox on its branch. False when there was nothing to commit.
pub fn commit_worktree<'a>(tree: &'a Worktree, message: &'a str) -> BoxFuture<'a, Result<bool>> {
    Box::pin(async move {
        let slow = GitOptions {
            timeout: Some(COMMIT_TIMEOUT),
            ..GitOptions::default()
        };
        must_git(&tree.path, &["add", "--all"], slow.clone()).await?;
        let args = ["diff", "--cached", "--quiet"];
        if git(&tree.path, &args, GitOptions::default()).await.ok {
            return Ok(false);
        }
        let args = ["config", "--get", "user.email"];
        let email = git(&tree.path, &args, GitOptions::default()).await;
        let mut args = Vec::new();
        if email.text().trim().is_empty() {
            args.extend([
                "-c",
                "user.name=Flecten",
                "-c",
                "user.email=flecten@localhost",
            ]);
        }
        // Hooks of the checkout expect its dependencies and a signature would ask for a password.
        args.extend(["-c", "commit.gpgsign=false", "commit"]);
        args.extend(["--no-verify", "--quiet", "-m", message]);
        must_git(&tree.path, &args, slow).await?;
        Ok(true)
    })
}

/// Every committed change of the sandbox as one patch against its base, in the bytes of its files.
pub fn sandbox_patch(tree: &Worktree) -> BoxFuture<'_, Result<Vec<u8>>> {
    diff(&tree.path, &tree.base, "HEAD")
}

/// What `apply` still has to bring: all of it, or what came after `applied` while the checkout
/// still holds the earlier part.
pub(super) async fn unapplied_patch(
    repo: &Repo,
    tree: &Worktree,
    applied: Option<&str>,
) -> Result<Vec<u8>> {
    if let Some(applied) = applied {
        let options = GitOptions {
            input: Some(diff(&tree.path, &tree.base, applied).await?),
            ..GitOptions::default()
        };
        let args = ["apply", "--reverse", "--check", "--whitespace=nowarn", "-"];
        if git(&repo.top, &args, options).await.ok {
            return diff(&tree.path, applied, "HEAD").await;
        }
    }
    sandbox_patch(tree).await
}

fn diff<'a>(path: &'a Path, from: &'a str, to: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
    Box::pin(async move {
        // Settings of the person can color a patch, drop its prefixes or convert the files in it.
        let args = [
            "diff",
            "--binary",
            "--full-index",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            from,
            to,
        ];
        let patch = must_git(path, &args, GitOptions::default()).await?;
        Ok(patch.stdout)
    })
}

/// Whether the branch of the sandbox is already part of what the checkout is on.
pub fn merged_into<'a>(top: &'a Path, tree: &'a Worktree) -> BoxFuture<'a, bool> {
    Box::pin(async move {
        let args = ["merge-base", "--is-ancestor", &tree.branch, "HEAD"];
        git(top, &args, GitOptions::default()).await.ok
    })
}

/// Applies a patch to the working tree of the checkout, whole or not at all. When it does not fit,
/// every file stays as it was and the answer is what git said.
pub fn apply_patch(repo: &Repo, patch: Vec<u8>) -> BoxFuture<'static, Result<Option<String>>> {
    let top = repo.top.clone();
    let work = Box::pin(async move {
        let options = GitOptions {
            input: Some(patch),
            ..GitOptions::default()
        };
        let args = ["apply", "--check", "--whitespace=nowarn", "-"];
        let check = git(&top, &args, options.clone()).await;
        if !check.ok {
            return Ok(Some(match tail(&check.stderr) {
                "" => "the patch does not apply".to_owned(),
                said => said.to_owned(),
            }));
        }
        must_git(&top, &["apply", "--whitespace=nowarn", "-"], options).await?;
        Ok(None)
    });
    repositories().run(&repo.key(), "patch of a sandbox", work, &Abort::new())
}
