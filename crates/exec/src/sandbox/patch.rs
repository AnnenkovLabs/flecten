//! How the work of a sandbox leaves it: as commits on its branch and as one patch.

use std::path::Path;

use fl_base::{Abort, BoxFuture, Result};

use super::git::{GitOptions, Repo, git, must_git, repositories, tail};
use super::worktree::Worktree;

/// Commits everything in the sandbox on its branch. False when there was nothing to commit.
pub fn commit_worktree<'a>(tree: &'a Worktree, message: &'a str) -> BoxFuture<'a, Result<bool>> {
    Box::pin(async move {
        must_git(&tree.path, &["add", "--all"], GitOptions::default()).await?;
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
        must_git(&tree.path, &args, GitOptions::default()).await?;
        Ok(true)
    })
}

/// Every committed change of the sandbox as one patch against its base, in the bytes of its files.
pub fn sandbox_patch(tree: &Worktree) -> BoxFuture<'_, Result<Vec<u8>>> {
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
            &tree.base,
            "HEAD",
        ];
        let patch = must_git(&tree.path, &args, GitOptions::default()).await?;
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
