//! Git as a move runs it: no hooks, no file system monitor, an identity of its own and a limit of
//! time and output for every call.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use fl_base::git::{GitCall, GitEnvironment, GitOutput, git_base_environment, run_git};
use fl_base::{Abort, BoxFuture, Error, Result, abortable, env};
use fl_exec::sandbox::{nul_fields, tail};
use fl_proto_services::moves::MoveErrorCode;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

use crate::error::{failed, move_error};

const MAX_OUTPUT: usize = 64 * 1024 * 1024;
/// One call never outlives this, whatever the signal of the operation allows.
const CALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Hooks and the file system monitor of the user never run while a chat is carried.
pub(crate) const QUIET_CONFIG: [&str; 6] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.quotePath=false",
];

/// For `info/attributes` of a store of ours: no conversion of any file.
pub(crate) const RAW_ATTRIBUTES: &str = "* -text -filter -eol -ident -working-tree-encoding\n";

/// A folder to run git in, with its environment and the signal of the operation.
#[derive(Clone, Debug)]
pub(crate) struct Git {
    cwd: PathBuf,
    env: GitEnvironment,
    abort: Abort,
}

impl Git {
    pub(crate) fn new(cwd: &Path, abort: &Abort) -> Self {
        let mut environment = git_base_environment();
        for (name, value) in [
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GIT_OPTIONAL_LOCKS", "0"),
            ("GIT_LFS_SKIP_SMUDGE", "1"),
            ("GIT_AUTHOR_NAME", "Flecten"),
            ("GIT_AUTHOR_EMAIL", "flecten@localhost"),
            ("GIT_COMMITTER_NAME", "Flecten"),
            ("GIT_COMMITTER_EMAIL", "flecten@localhost"),
        ] {
            environment.insert(name.to_owned(), value.into());
        }
        Self {
            cwd: cwd.to_owned(),
            env: environment,
            abort: abort.clone(),
        }
    }

    /// The same with one more variable.
    pub(crate) fn with_env(&self, name: &str, value: impl Into<OsString>) -> Self {
        let mut git = self.clone();
        git.env.insert(name.to_owned(), value.into());
        git
    }

    pub(crate) fn abort(&self) -> &Abort {
        &self.abort
    }

    /// Runs git; every exit code is a result. The signal is looked at before a call and never stops
    /// one under way: a killed git leaves its locks and half of its files in the user's folder.
    pub(crate) fn output<'a>(
        &'a self,
        args: &'a [&'a str],
        input: Option<Vec<u8>>,
    ) -> BoxFuture<'a, Result<GitOutput>> {
        Box::pin(async move {
            self.abort.check()?;
            let all: Vec<&str> = QUIET_CONFIG.iter().chain(args).copied().collect();
            let call = GitCall {
                input,
                deadline: Some(tokio::time::Instant::now() + CALL_TIMEOUT),
                max_output: Some(MAX_OUTPUT),
            };
            let mut out = run_git(OsStr::new("git"), &all, &self.cwd, &self.env, call)
                .await
                .map_err(|error| not_started(&error))?;
            if out.timed_out {
                out.stderr = "git timed out".to_owned();
            } else if out.truncated {
                out.stderr = "git printed too much".to_owned();
            }
            Ok(out)
        })
    }

    /// The output of a call that may fail; `None` when it did.
    pub(crate) async fn try_run(&self, args: &[&str]) -> Result<Option<String>> {
        let out = self.output(args, None).await?;
        Ok(succeeded(&out).then(|| out.text()))
    }

    pub(crate) async fn run(&self, args: &[&str]) -> Result<String> {
        self.feed(args, None).await
    }

    /// `run` with bytes on stdin.
    pub(crate) async fn feed(&self, args: &[&str], input: Option<Vec<u8>>) -> Result<String> {
        let out = self.output(args, input).await?;
        if !succeeded(&out) {
            let command = args.first().copied().unwrap_or_default();
            return Err(failed(format!(
                "git {command} failed: {}",
                tail(&out.stderr)
            )));
        }
        Ok(out.text())
    }

    /// The single line a command answers with.
    pub(crate) async fn line(&self, args: &[&str]) -> Result<String> {
        Ok(self.run(args).await?.trim().to_owned())
    }

    /// `run` of a listing that separates its fields with zero bytes.
    pub(crate) async fn list(&self, args: &[&str]) -> Result<Vec<String>> {
        Ok(nul_fields(&self.run(args).await?)
            .into_iter()
            .map(str::to_owned)
            .collect())
    }

    /// Reads a listing too long to keep, line by line. `read` answering true ends it early.
    pub(crate) fn scan<'a>(
        &'a self,
        args: &'a [&'a str],
        read: &'a mut (dyn FnMut(&str) -> bool + Send),
    ) -> BoxFuture<'a, Result<()>> {
        let work = Box::pin(async move {
            let mut command = tokio::process::Command::new("git");
            command
                .args(QUIET_CONFIG)
                .args(args)
                .current_dir(&self.cwd)
                .env_clear()
                .envs(&self.env)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            #[cfg(windows)]
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            let mut child = command
                .spawn()
                .map_err(|error| not_started(&error.into()))?;
            let (Some(out), Some(mut errors)) = (child.stdout.take(), child.stderr.take()) else {
                return Err(Error::internal("the pipes of a new process are missing"));
            };
            let messages = async move {
                let mut text = Vec::new();
                errors.read_to_end(&mut text).await.map(|_| text)
            };
            let lines = async move {
                let mut lines = BufReader::new(out).lines();
                while let Some(line) = lines.next_line().await? {
                    if read(&line) {
                        return Ok::<_, std::io::Error>(true);
                    }
                }
                Ok(false)
            };
            tokio::pin!(messages, lines);
            let (mut stderr, mut done) = (None, None);
            while done.is_none() {
                tokio::select! {
                    text = &mut messages, if stderr.is_none() => stderr = Some(text?),
                    early = &mut lines => done = Some(early?),
                }
            }
            if done == Some(true) {
                return Ok(());
            }
            let status = child.wait().await?;
            if !status.success() {
                let stderr = match stderr {
                    Some(text) => text,
                    None => messages.await?,
                };
                let command = args.first().copied().unwrap_or_default();
                let said = String::from_utf8_lossy(&stderr);
                return Err(failed(format!("git {command} failed: {}", tail(&said))));
            }
            Ok(())
        });
        abortable(work, &self.abort.with_timeout(CALL_TIMEOUT))
    }
}

pub(crate) fn succeeded(out: &GitOutput) -> bool {
    out.code == 0 && !out.timed_out && !out.truncated
}

// A missing folder also fails to start; only a missing program is `no_git`.
fn not_started(error: &Error) -> Error {
    let code = match env::which("git") {
        Some(_) => MoveErrorCode::Failed,
        None => MoveErrorCode::NoGit,
    };
    move_error(code, &error.to_string())
}

/// Lines of `text` for a listing on stdin, each ended by a zero byte.
pub(crate) fn zero_ended<S: AsRef<str>>(paths: &[S]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for path in paths {
        bytes.extend_from_slice(path.as_ref().as_bytes());
        bytes.push(0);
    }
    bytes
}
