//! Git as the sandboxes use it: it never asks and leaves the settings of the caller alone.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use fl_base::git::{GitCall, git_base_environment, run_git};
use fl_base::{BoxFuture, Error, KeyedSerializer, Result, strings, utf16};
use tokio::time::Instant;

use super::codes;

const GIT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;

/// What git answered. A git that could not run answers with code 127.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitResult {
    /// It ended with 0 and its output is whole.
    pub ok: bool,
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

impl GitResult {
    /// Standard output as text.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

#[derive(Debug, Clone, Default)]
pub struct GitOptions {
    pub input: Option<Vec<u8>>,
    /// 30 seconds when absent.
    pub timeout: Option<Duration>,
}

/// The checkout a sandbox is cut from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    /// Top folder of the checkout the project lives in.
    pub top: PathBuf,
    /// Git folder that every worktree of the repository shares.
    pub common_dir: PathBuf,
}

impl Repo {
    /// The key of this repository in `repositories`.
    pub fn key(&self) -> String {
        self.common_dir.to_string_lossy().into_owned()
    }
}

/// A repository and the commit its checkout is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocatedRepo {
    pub repo: Repo,
    pub head: String,
}

/// Runs git without optional locks, so that a status in one worktree does not fight a commit in
/// another.
pub fn git<'a>(
    cwd: &'a Path,
    args: &'a [&'a str],
    options: GitOptions,
) -> BoxFuture<'a, GitResult> {
    Box::pin(async move {
        let mut environment = git_base_environment();
        environment.insert("GIT_TERMINAL_PROMPT".to_owned(), "0".into());
        environment.insert("GIT_OPTIONAL_LOCKS".to_owned(), "0".into());
        let call = GitCall {
            input: options.input,
            deadline: Some(Instant::now() + options.timeout.unwrap_or(GIT_TIMEOUT)),
            max_output: Some(MAX_OUTPUT_BYTES),
        };
        match run_git(OsStr::new("git"), args, cwd, &environment, call).await {
            Ok(output) => GitResult {
                ok: output.code == 0 && !output.timed_out && !output.truncated,
                code: output.code,
                stdout: output.stdout,
                stderr: if output.timed_out {
                    "git timed out".to_owned()
                } else if output.truncated {
                    "git printed more than a sandbox reads".to_owned()
                } else {
                    output.stderr
                },
            },
            Err(error) => GitResult {
                code: 127,
                stderr: error.message,
                ..GitResult::default()
            },
        }
    })
}

/// Runs git, or fails with what git said.
pub fn must_git<'a>(
    cwd: &'a Path,
    args: &'a [&'a str],
    options: GitOptions,
) -> BoxFuture<'a, Result<GitResult>> {
    Box::pin(async move {
        let result = git(cwd, args, options).await;
        if result.ok {
            return Ok(result);
        }
        let name = args.first().copied().unwrap_or_default();
        let reason = match tail(&result.stderr) {
            "" => format!("exit code {}", result.code),
            said => said.to_owned(),
        };
        Err(failed(format!("git {name} failed: {reason}")))
    })
}

/// The end of what git said, short enough for a message.
pub fn tail(text: &str) -> &str {
    const MAX_UNITS: usize = 600;
    utf16::tail(strings::trim(text), MAX_UNITS)
}

pub(super) fn failed(message: String) -> Error {
    Error::new(codes::GIT_FAILED, message)
}

/// Fields of a listing that separates them with zero bytes.
pub fn nul_fields(text: &str) -> Vec<&str> {
    text.split('\0').filter(|field| !field.is_empty()).collect()
}

/// Finds the repository of a folder and the commit it is on.
pub fn locate_repo(cwd: &Path) -> BoxFuture<'_, Result<LocatedRepo>> {
    Box::pin(async move {
        let args = [
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-common-dir",
        ];
        let located = git(cwd, &args, GitOptions::default()).await;
        let text = located.text();
        let mut lines = text.lines().filter(|line| !line.is_empty());
        let (true, Some(top), Some(common_dir)) = (located.ok, lines.next(), lines.next()) else {
            return Err(Error::new(
                codes::NOT_A_REPOSITORY,
                "A sandbox is a git worktree: this folder is not inside a git repository.",
            ));
        };
        let repo = Repo {
            top: top.into(),
            common_dir: common_dir.into(),
        };
        let args = ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"];
        let head = git(&repo.top, &args, GitOptions::default()).await;
        if !head.ok {
            return Err(Error::new(
                codes::NO_COMMITS,
                "A sandbox starts from a commit: this repository has none yet.",
            ));
        }
        let head = head.text().trim().to_owned();
        Ok(LocatedRepo { repo, head })
    })
}

/// One writer per repository, so that branch and worktree changes of parallel sandboxes never race.
/// The key is `Repo::key`.
pub fn repositories() -> &'static KeyedSerializer {
    static REPOSITORIES: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);
    &REPOSITORIES
}
