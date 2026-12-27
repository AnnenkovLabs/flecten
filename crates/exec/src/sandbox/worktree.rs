//! Worktrees of a repository: which there are, new ones and their removal.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fl_base::paths::canonical_existing_path;
use fl_base::{Abort, BoxFuture, Error, Result};

use super::git::{GitOptions, LocatedRepo, Repo, failed, git, must_git, repositories, tail};

/// Start of the branch names of sandboxes.
pub const SANDBOX_BRANCH_PREFIX: &str = "flecten/";
const CHECKOUT_TIMEOUT: Duration = Duration::from_secs(180);
/// How long Windows may take to let go of a folder whose program has ended.
const HELD: Duration = Duration::from_secs(5);

/// A worktree with the branch and the commit it was cut from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
    pub base: String,
}

/// What git lists as a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    pub path: PathBuf,
    /// Nothing when it is on no branch.
    pub branch: Option<String>,
}

/// A worktree to make.
#[derive(Debug, Clone, Default)]
pub struct NewWorktree {
    pub id: String,
    /// Folder of the worktree folders.
    pub root: PathBuf,
    /// The commit the checkout is on when absent.
    pub base: Option<String>,
    /// Instead of a new `flecten/<id>`; an existing one is moved to the base first.
    pub branch: Option<String>,
    /// `-c` settings of git for the checkout.
    pub config: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedWorktree {
    pub tree: Worktree,
    /// The branch was there before.
    pub existed: bool,
}

/// A path in the form in which two names of one folder are equal.
pub fn comparable(path: &Path) -> PathBuf {
    let real = canonical_existing_path(path).unwrap_or_else(|_| path.to_owned());
    if cfg!(windows) {
        return PathBuf::from(real.to_string_lossy().replace('\\', "/").to_lowercase());
    }
    real
}

/// The main checkout and then every worktree that git knows of the repository.
pub fn list_checkouts(top: &Path) -> BoxFuture<'_, Vec<Checkout>> {
    Box::pin(async move {
        // The form with zero bytes needs git 2.36, and older ones are still common.
        let args = ["worktree", "list", "--porcelain"];
        let listed = git(top, &args, GitOptions::default()).await;
        if listed.ok {
            parse_checkouts(&listed.text())
        } else {
            Vec::new()
        }
    })
}

fn parse_checkouts(listing: &str) -> Vec<Checkout> {
    let mut checkouts: Vec<Checkout> = Vec::new();
    for line in listing.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            checkouts.push(Checkout {
                path: path.into(),
                branch: None,
            });
        } else if let (Some(branch), Some(current)) = (
            line.strip_prefix("branch refs/heads/"),
            checkouts.last_mut(),
        ) {
            current.branch = Some(branch.to_owned());
        }
    }
    checkouts
}

async fn registered(top: &Path, path: &Path) -> bool {
    let wanted = comparable(path);
    let checkouts = list_checkouts(top).await;
    checkouts
        .iter()
        .any(|known| comparable(&known.path) == wanted)
}

/// `ensure_excluded` for the repository `project` is in, found without git: the settings of a project
/// nobody trusts yet can run programs.
pub fn exclude_state(project: &Path) -> Result<()> {
    let Some(top) = project.ancestors().find(|top| top.join(".git").exists()) else {
        return Ok(());
    };
    let folder = top.join(".git");
    let common_dir = if folder.is_dir() {
        Some(folder)
    } else {
        crate::os_sandbox::git_folders(top).pop()
    };
    match common_dir.filter(|common_dir| common_dir.is_dir()) {
        Some(common_dir) => ensure_excluded(&common_dir),
        None => Ok(()),
    }
}

/// Keeps the state folders of the app out of `git status` and out of commits in every worktree.
pub fn ensure_excluded(common_dir: &Path) -> Result<()> {
    // Skills, agents, modules and the setup of worktrees are written to be shared.
    const EXCLUDED: [&str; 6] = [
        "**/.flecten/*",
        "!**/.flecten/skills/",
        "!**/.flecten/agents/",
        "!**/.flecten/modules/",
        "!**/.flecten/sandbox.json",
        ".flecten-scratch/",
    ];
    let folder = common_dir.join("info");
    let file = folder.join("exclude");
    let current = fs::read(&file).unwrap_or_default();
    let text = String::from_utf8_lossy(&current);
    let missing: Vec<&str> = EXCLUDED
        .into_iter()
        .filter(|entry| !text.lines().any(|line| line.trim() == *entry))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(&folder).map_err(|error| Error::file("create", &folder, error))?;
    let lead = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .and_then(|mut file| writeln!(file, "{lead}{}", missing.join("\n")))
        .map_err(|error| Error::file("write", &file, error))
}

async fn resolve_base(repo: &LocatedRepo, base: Option<&str>) -> Result<String> {
    let Some(base) = base else {
        return Ok(repo.head.clone());
    };
    if !base.starts_with('-') {
        let commit = format!("{base}^{{commit}}");
        let args = ["rev-parse", "--verify", "--quiet", commit.as_str()];
        let resolved = git(&repo.repo.top, &args, GitOptions::default()).await;
        if resolved.ok {
            return Ok(resolved.text().trim().to_owned());
        }
    }
    Err(failed(format!(
        "The sandbox base \"{base}\" is not a commit."
    )))
}

/// Cuts a worktree on its own branch from a fixed commit. Uncommitted work of the checkout is never
/// carried over: a sandbox starts from what git has.
pub fn create_worktree(
    repo: &LocatedRepo,
    new: NewWorktree,
) -> BoxFuture<'static, Result<CreatedWorktree>> {
    let located = repo.clone();
    let work = Box::pin(async move { create(&located, new).await });
    repositories().run(&repo.repo.key(), "new worktree", work, &Abort::new())
}

async fn create(repo: &LocatedRepo, new: NewWorktree) -> Result<CreatedWorktree> {
    let top = &repo.repo.top;
    let base = resolve_base(repo, new.base.as_deref()).await?;
    let path = new.root.join(&new.id);
    let branch = new
        .branch
        .unwrap_or_else(|| format!("{SANDBOX_BRANCH_PREFIX}{}", new.id));
    let reference = format!("refs/heads/{branch}");
    let args = ["rev-parse", "--verify", "--quiet", reference.as_str()];
    let known = git(top, &args, GitOptions::default()).await;
    let before = known.ok.then(|| known.text().trim().to_owned());
    if before.is_some() {
        // Moving it would leave the files of that checkout on another commit than its branch.
        let checkouts = list_checkouts(top).await;
        let holder = checkouts
            .iter()
            .find(|checkout| checkout.branch.as_ref() == Some(&branch));
        if let Some(holder) = holder {
            let holder = holder.path.display();
            return Err(failed(format!(
                "The branch {branch} is checked out in {holder}."
            )));
        }
    }
    ensure_excluded(&repo.repo.common_dir)?;
    fs::create_dir_all(&new.root).map_err(|error| Error::file("create", &new.root, error))?;
    if let Some(before) = &before {
        let args = ["update-ref", &reference, &base, before];
        must_git(top, &args, GitOptions::default()).await?;
    }
    let folder = path.to_string_lossy();
    let mut args: Vec<&str> = new.config.iter().map(String::as_str).collect();
    args.extend(["worktree", "add"]);
    if before.is_some() {
        args.extend([&*folder, &branch]);
    } else {
        args.extend(["-b", &branch, &folder, &base]);
    }
    let options = GitOptions {
        timeout: Some(CHECKOUT_TIMEOUT),
        ..GitOptions::default()
    };
    let added = git(top, &args, options).await;
    // A hook that fails after the checkout gives an error although git has the worktree. A
    // checkout that was cut off leaves it locked and half filled.
    if !added.ok && (!registered(top, &path).await || half_made(&path).await) {
        let args = ["worktree", "remove", "--force", "--force", &*folder];
        git(top, &args, GitOptions::default()).await;
        let args = match &before {
            Some(before) => ["update-ref", &reference, before, &base],
            None => ["update-ref", "-d", &reference, &base],
        };
        git(top, &args, GitOptions::default()).await;
        let reason = tail(&added.stderr);
        return Err(failed(format!("git worktree add failed: {reason}")));
    }
    Ok(CreatedWorktree {
        existed: before.is_some(),
        tree: Worktree { path, branch, base },
    })
}

/// Whether git still holds the lock it takes while it fills a new worktree.
async fn half_made(path: &Path) -> bool {
    let args = ["rev-parse", "--git-path", "locked"];
    let lock = git(path, &args, GitOptions::default()).await;
    !lock.ok || path.join(lock.text().trim()).exists()
}

/// Removes the worktree, and its branch unless the caller keeps it. The caller has decided that the
/// work may go.
pub fn remove_worktree(
    repo: &Repo,
    tree: &Worktree,
    keep_branch: bool,
) -> BoxFuture<'static, Result<()>> {
    let (top, tree) = (repo.top.clone(), tree.clone());
    let work = Box::pin(async move { remove(&top, &tree, keep_branch).await });
    repositories().run(&repo.key(), "removal of a worktree", work, &Abort::new())
}

async fn remove(top: &Path, tree: &Worktree, keep_branch: bool) -> Result<()> {
    if registered(top, &tree.path).await {
        let folder = tree.path.to_string_lossy();
        let args = ["worktree", "remove", "--force", &*folder];
        let removed = git(top, &args, GitOptions::default()).await;
        // On Windows a program that just ended may still hold the folder. Git has forgotten the
        // worktree by then, and what is left of it goes below.
        if !removed.ok && registered(top, &tree.path).await {
            let reason = tail(&removed.stderr);
            return Err(failed(format!("git worktree remove failed: {reason}")));
        }
    }
    // Ignored files that stayed, such as the state of the app, are not git's to delete.
    let limit = Instant::now() + HELD;
    loop {
        match tokio::fs::remove_dir_all(&tree.path).await {
            Err(error) if error.kind() == ErrorKind::NotFound => break,
            Err(_) if cfg!(windows) && Instant::now() < limit => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(error) => return Err(Error::file("remove", &tree.path, error)),
            Ok(()) => break,
        }
    }
    git(top, &["worktree", "prune"], GitOptions::default()).await;
    if !keep_branch {
        git(top, &["branch", "-D", &tree.branch], GitOptions::default()).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Checkout, parse_checkouts};

    #[test]
    fn a_checkout_may_be_on_no_branch() {
        let listing = "worktree /a b\r\nHEAD 1\r\nbranch refs/heads/main\r\n\r\n\
                       worktree /c\nHEAD 2\ndetached\n\nworktree /d\nbranch refs/heads/x/y\n";
        let checkout = |path: &str, branch: Option<&str>| Checkout {
            path: path.into(),
            branch: branch.map(str::to_owned),
        };
        assert_eq!(
            parse_checkouts(listing),
            [
                checkout("/a b", Some("main")),
                checkout("/c", None),
                checkout("/d", Some("x/y"))
            ]
        );
    }
}
