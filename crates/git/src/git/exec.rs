//! Running `git` and `gh` with the person's environment, without prompts.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fl_base::redact::redact;
use fl_base::{Abort, BoxFuture, Code, Error, Result, paths, strings, utf16};

use super::spawn::execute;

const MAX_BYTES: usize = 8 * 1024 * 1024;

const TIMEOUT: Duration = Duration::from_secs(30);

/// Hears every line a command prints, redacted.
pub type LineSink = Arc<dyn Fn(String) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binary {
    Git,
    Gh,
}

/// How a command is run.
#[derive(Clone)]
pub struct RunOptions {
    pub signal: Abort,
    pub timeout: Duration,
    pub input: Option<Vec<u8>>,
    /// Most bytes of stdout (the first) and of stderr (the last) that are kept.
    pub max_bytes: usize,
    pub on_line: Option<LineSink>,
    pub env: Vec<(String, OsString)>,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            signal: Abort::new(),
            timeout: TIMEOUT,
            input: None,
            max_bytes: MAX_BYTES,
            on_line: None,
            env: Vec::new(),
        }
    }
}

impl RunOptions {
    pub fn with_signal(signal: &Abort) -> Self {
        Self {
            signal: signal.clone(),
            ..Self::default()
        }
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// How a command ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandResult {
    pub ok: bool,
    pub code: i32,
    pub stdout: String,
    /// What the program wrote, or why it was stopped.
    pub stderr: String,
    pub truncated: bool,
    /// The program is not installed.
    pub missing: bool,
    /// Why it was stopped before it ended.
    pub stopped: Option<Code>,
}

/// Runs a command in `cwd`. Every ending, also a failure to start, is a result.
pub fn run<'a>(
    binary: Binary,
    cwd: &'a Path,
    args: &'a [&'a str],
    options: &'a RunOptions,
) -> BoxFuture<'a, CommandResult> {
    Box::pin(async move {
        let name = match binary {
            Binary::Git => "git",
            Binary::Gh => "gh",
        };
        let mut result = execute(name.into(), cwd, args, options).await;
        if binary == Binary::Gh && result.missing {
            // Apps started from the desktop often lack the folders a shell adds to PATH.
            let mut folders = vec![PathBuf::from("/opt/homebrew/bin"), "/usr/local/bin".into()];
            folders.push(paths::home_dir().join(".local/bin"));
            for folder in folders {
                result = execute(folder.join(name), cwd, args, options).await;
                if !result.missing {
                    break;
                }
            }
        }
        result
    })
}

/// The failure of a git command, in git's own words.
pub fn git_error(result: &CommandResult) -> Error {
    let text = redact(&result.stderr);
    let text = strings::trim(&text);
    let message = if text.is_empty() {
        format!("git exited with code {}.", result.code)
    } else if utf16::len(text) <= 1200 {
        text.to_owned()
    } else {
        // A hook often names the fault first and sums up last.
        format!(
            "{}\n...\n{}",
            utf16::head(text, 600),
            utf16::tail(text, 600)
        )
    };
    Error::new(result.stopped.unwrap_or(Code::new("git")), message)
}

/// The stdout of a git command that has to succeed.
pub fn must_git<'a>(
    cwd: &'a Path,
    args: &'a [&'a str],
    options: &'a RunOptions,
) -> BoxFuture<'a, Result<String>> {
    Box::pin(async move {
        let result = run(Binary::Git, cwd, args, options).await;
        if result.ok {
            Ok(result.stdout)
        } else {
            Err(git_error(&result))
        }
    })
}

/// The top folder of the repository `cwd` is in.
pub fn repo_top<'a>(cwd: &'a Path, options: &'a RunOptions) -> BoxFuture<'a, Option<PathBuf>> {
    Box::pin(async move {
        let result = run(Binary::Git, cwd, &["rev-parse", "--show-toplevel"], options).await;
        result.ok.then(|| PathBuf::from(chomp(&result.stdout)))
    })
}

/// Output of git without its closing line break.
pub(super) fn chomp(text: &str) -> &str {
    text.strip_suffix('\n').unwrap_or(text)
}
