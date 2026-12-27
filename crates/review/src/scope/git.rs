//! One read-only git command with bounded output, a timeout and cancellation.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

use fl_base::git::{GitCall, GitEnvironment, run_git};
use fl_base::{Abort, abortable, truncate::cut_head};
use tokio::time::Instant;

const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_STDOUT: usize = 6 * 1024 * 1024;
const MAX_STDERR: usize = 64 * 1024;

/// What a command ended with. Failures are values: callers decide what a missing ref means.
#[derive(Debug, Default)]
pub(crate) struct GitResult {
    /// Exit code 0, or the output was cut at the byte limit on purpose.
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
}

#[derive(Clone, Default)]
pub(crate) struct GitOptions {
    pub signal: Abort,
    pub max_bytes: Option<usize>,
    /// The revision whose `.gitattributes` count; without it those of the working tree do.
    pub attributes: Option<String>,
}

fn failed(message: &str) -> GitResult {
    GitResult {
        stderr: message.to_owned(),
        ..GitResult::default()
    }
}

fn environment() -> GitEnvironment {
    let mut environment: BTreeMap<_, _> = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value)))
        .collect();
    environment.insert("GIT_TERMINAL_PROMPT".to_owned(), "0".into());
    environment
}

/// Runs git in `cwd`. Arguments never pass through a shell.
pub(crate) async fn git(cwd: &Path, args: &[&str], options: &GitOptions) -> GitResult {
    if options.signal.is_aborted() {
        return failed("cancelled");
    }
    let mut full = vec!["--no-optional-locks", "--literal-pathspecs"];
    full.extend_from_slice(args);
    let mut environment = environment();
    if let Some(revision) = &options.attributes {
        environment.insert("GIT_ATTR_SOURCE".to_owned(), revision.into());
    }
    let call = GitCall {
        input: None,
        deadline: Some(Instant::now() + TIMEOUT),
        max_output: Some(options.max_bytes.unwrap_or(MAX_STDOUT)),
    };
    let work = run_git(OsStr::new("git"), &full, cwd, &environment, call);
    let ran = abortable(Box::pin(async { Ok(work.await) }), &options.signal).await;
    match ran {
        Ok(Ok(output)) if !output.timed_out => GitResult {
            ok: output.code == 0 || output.truncated,
            stdout: output.text(),
            stderr: fl_base::strings::trim(cut_head(&output.stderr, MAX_STDERR)).to_owned(),
            truncated: output.truncated,
        },
        // It did not start, or the folder is not trusted: the reason is git's to tell.
        Ok(Err(error)) => failed(&error.message),
        _ => failed("Git command timed out or was cancelled."),
    }
}

/// The trimmed output of a command that must succeed, or nothing.
pub(crate) async fn git_line(cwd: &Path, args: &[&str], signal: &Abort) -> Option<String> {
    let options = GitOptions {
        signal: signal.clone(),
        max_bytes: None,
        attributes: None,
    };
    let result = git(cwd, args, &options).await;
    let line = fl_base::strings::trim(&result.stdout);
    (result.ok && !line.is_empty()).then(|| line.to_owned())
}
