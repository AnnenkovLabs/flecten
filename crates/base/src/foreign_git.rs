//! Git in a folder that the user does not trust. A `.git` that came with the folder can name
//! programs in its settings, and `git status` already runs them. Such a folder gets no git at all
//! until it is trusted, and no hooks. A process serves one project, so the answer is kept once.

use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};
use std::time::Duration;

use tokio::time::Instant;

use crate::git::{GitCall, git_base_environment, start_git};
use crate::{BoxFuture, Error, Result};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gate {
    Trusted,
    /// The settings name no program; the hooks stay off.
    NoHooks,
    Closed,
}

static GATE: RwLock<Gate> = RwLock::new(Gate::Trusted);

/// More repositories inside one folder than this are not looked through.
const MAX_REPOSITORIES: usize = 200;
const LOOK_TIMEOUT: Duration = Duration::from_secs(10);

fn gate() -> Gate {
    *GATE.read().unwrap_or_else(PoisonError::into_inner)
}

fn set(gate: Gate) {
    *GATE.write().unwrap_or_else(PoisonError::into_inner) = gate;
}

/// Tells git whether the user trusts the project in `root`. Call it before the first other git.
pub fn set_git_trust(root: &Path, trusted: bool) -> BoxFuture<'_, ()> {
    Box::pin(async move {
        if trusted {
            return set(Gate::Trusted);
        }
        set(Gate::Closed);
        if !names_programs(root).await {
            set(Gate::NoHooks);
        }
    })
}

/// Fails while git must not run in the project.
pub fn check_git_trust() -> Result<()> {
    if gate() == Gate::Closed {
        return Err(Error::invalid(
            "The Git settings of this project can run programs. Trust the project to use Git in it.",
        ));
    }
    Ok(())
}

/// What a git process gets on top of its `environment` in a folder that is not trusted.
pub fn untrusted_git_variables(
    read: &dyn Fn(&str) -> Option<OsString>,
) -> BTreeMap<String, OsString> {
    if gate() != Gate::NoHooks {
        return BTreeMap::new();
    }
    let set = read("GIT_CONFIG_COUNT").and_then(|count| count.to_str()?.parse::<usize>().ok());
    let next = set.unwrap_or(0);
    BTreeMap::from([
        ("GIT_CONFIG_COUNT".to_owned(), (next + 1).to_string().into()),
        (format!("GIT_CONFIG_KEY_{next}"), "core.hooksPath".into()),
        (format!("GIT_CONFIG_VALUE_{next}"), "/dev/null".into()),
    ])
}

/// Whether the value of a setting is a program or a command line for git.
fn is_program(key: &str) -> bool {
    let key = key.to_lowercase();
    let (section, name) = (
        key.split('.').next().unwrap_or_default(),
        key.rsplit('.').next().unwrap_or_default(),
    );
    match section {
        "filter" => ["clean", "smudge", "process"].contains(&name),
        "diff" => ["external", "command", "textconv"].contains(&name),
        "merge" => name == "driver",
        "gpg" => ["program", "defaultkeycommand"].contains(&name),
        "credential" => name == "helper",
        "remote" => ["uploadpack", "receivepack", "vcs"].contains(&name),
        "core" => [
            "fsmonitor",
            "sshcommand",
            "gitproxy",
            "askpass",
            "editor",
            "pager",
            "alternaterefscommand",
        ]
        .contains(&name),
        "sequence" => name == "editor",
        "pager" | "alias" => true,
        _ => false,
    }
}

async fn ask(folder: &Path, args: &[&str]) -> Option<String> {
    let mut environment = git_base_environment();
    environment.insert("GIT_OPTIONAL_LOCKS".to_owned(), "0".into());
    let call = GitCall {
        deadline: Some(Instant::now() + LOOK_TIMEOUT),
        ..GitCall::default()
    };
    let all: Vec<&str> = ["-c", "core.fsmonitor=false"]
        .iter()
        .chain(args)
        .copied()
        .collect();
    let out = start_git(OsStr::new("git"), &all, folder, &environment, call).await;
    out.ok().filter(|out| out.code == 0).map(|out| out.text())
}

/// The settings of the repository itself, of the ones it includes and of the repositories inside.
/// What cannot be read counts as dangerous. `config` and `ls-files` run no program of a filter.
async fn names_programs(root: &Path) -> bool {
    let mut left = vec![root.to_owned()];
    let mut seen = HashSet::<PathBuf>::new();
    while let Some(folder) = left.pop() {
        // Not a repository, or a submodule that is not checked out: it answers for its parent.
        let Some(top) = ask(&folder, &["rev-parse", "--show-toplevel"]).await else {
            if folder.join(".git").exists() {
                return true;
            }
            continue;
        };
        let top = PathBuf::from(top.trim_end_matches(['\n', '\r']));
        if !seen.insert(top.clone()) {
            continue;
        }
        if seen.len() > MAX_REPOSITORIES {
            return true;
        }
        let settings = [
            "config",
            "--list",
            "--show-scope",
            "--name-only",
            "-z",
            "--includes",
        ];
        let Some(settings) = ask(&top, &settings).await else {
            return true;
        };
        let words: Vec<&str> = settings.split('\0').collect();
        let own = |scope: &str| scope == "local" || scope == "worktree";
        let (named, _) = words.as_chunks::<2>();
        if named
            .iter()
            .any(|[scope, name]| own(scope) && is_program(name))
        {
            return true;
        }
        let Some(files) = ask(&top, &["ls-files", "--stage", "-z"]).await else {
            return true;
        };
        let inside = files.split('\0').filter(|line| line.starts_with("160000 "));
        left.extend(inside.filter_map(|line| Some(top.join(line.split_once('\t')?.1))));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn git(folder: &Path, args: &[&str]) {
        assert!(ask(folder, args).await.is_some(), "git {args:?}");
    }

    #[tokio::test]
    async fn settings_that_run_programs_are_found_in_every_repository() {
        let root = crate::testing::temp_dir();
        let top = root.canonicalize().unwrap();
        let inner = top.join("inner");
        assert!(!names_programs(&top).await, "a folder without git");
        std::fs::create_dir(&inner).unwrap();
        for folder in [&top, &inner] {
            git(folder, &["init", "--quiet"]).await;
        }
        let who = ["-c", "user.name=a", "-c", "user.email=a@localhost"];
        let commit = [&who[..], &["commit", "--allow-empty", "--quiet", "-m", "a"]].concat();
        git(&inner, &commit).await;
        git(&top, &["add", "inner"]).await;
        git(&top, &["config", "core.hooksPath", ".husky"]).await;
        assert!(!names_programs(&top).await, "plain settings");

        git(&inner, &["config", "filter.x.clean", "touch mark"]).await;
        assert!(names_programs(&top).await, "a repository inside");
        git(&inner, &["config", "--unset", "filter.x.clean"]).await;

        std::fs::write(top.join("more"), "[core]\n\tfsmonitor = ./run\n").unwrap();
        git(&top, &["config", "include.path", "../more"]).await;
        assert!(names_programs(&top).await, "an included file");
    }
}
