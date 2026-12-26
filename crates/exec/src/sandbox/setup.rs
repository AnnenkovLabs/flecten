//! How a fresh sandbox becomes runnable: the setup commands of its project.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::strings::{Utf8Decoder, lossy, trim};
use fl_base::{BoxFuture, Error, Result, json, utf16};
use fl_ports::KillSignal;
use fl_proto::check::{ensure, join, trimmed};
use fl_proto::{Issue, Validate, parsed};
use serde::Deserialize;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep_until, timeout};

use super::codes;
use crate::process::{CommandLine, DRAIN, ProcessScope, kill_process_tree};
use crate::terminal::shell_command;

/// The longest a new sandbox can take: 3 min of checkout, 30 min of setup and a minute to spare.
/// Every hop that waits for one adds a minute to the hop inside it, so the inner side answers first.
pub const SANDBOX_WAIT: Duration = Duration::from_secs(34 * 60);
const MAX_OUTPUT_UNITS: usize = 4000;

/// `.flecten/sandbox.json` of a project.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SandboxProjectConfig {
    /// Commands run once in a new sandbox, in order, such as an install of dependencies.
    #[serde(default)]
    pub setup: Vec<String>,
    /// For all commands together.
    #[serde(default = "default_timeout")]
    pub setup_timeout_seconds: u64,
}

fn default_timeout() -> u64 {
    300
}

impl Validate for SandboxProjectConfig {
    fn validate(&mut self, path: &str) -> std::result::Result<(), Issue> {
        let fits = self.setup.len() <= 16;
        ensure(fits, path, "setup", "Too big: expected at most 16 commands")?;
        for (at, command) in self.setup.iter_mut().enumerate() {
            trimmed(command, 1, 4000, &join(path, "setup"), &at.to_string())?;
        }
        ensure(
            (1..=1800).contains(&self.setup_timeout_seconds),
            path,
            "setupTimeoutSeconds",
            "Expected a number of seconds from 1 to 1800",
        )
    }
}

parsed!(SandboxProjectConfig);

/// Reads the sandbox settings of a checkout; nothing when the project has none.
pub fn load_sandbox_config(top: &Path) -> Result<Option<SandboxProjectConfig>> {
    let path = top.join(".flecten").join("sandbox.json");
    let Ok(bytes) = std::fs::read(&path) else {
        return Ok(None);
    };
    let text = lossy(bytes);
    let path = path.display();
    let invalid = |message| Error::new(codes::INVALID_CONFIG, message);
    let value = json::parse(&text).map_err(|_| invalid(format!("{path} is not valid JSON.")))?;
    let config = SandboxProjectConfig::parse(value).map_err(|issue| {
        let place = if issue.path.is_empty() {
            "(root)"
        } else {
            &issue.path
        };
        invalid(format!("{path}: {place}: {}", issue.message))
    })?;
    Ok(Some(config))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupResult {
    pub ok: bool,
    /// The command that failed or ran last, with the end of its output.
    pub command: String,
    pub output: String,
}

/// Runs the setup commands of a project in a new sandbox. The first failure stops the rest; a
/// command that takes longer than `limit` for all of them ends with everything it started. What a
/// finished command left in the background goes on.
pub fn run_setup<'a>(
    commands: &'a [String],
    cwd: &'a Path,
    env: &'a BTreeMap<String, String>,
    limit: Duration,
) -> BoxFuture<'a, SetupResult> {
    Box::pin(async move {
        let deadline = Instant::now() + limit;
        let mut last = SetupResult {
            ok: true,
            command: String::new(),
            output: String::new(),
        };
        for command in commands {
            let (ok, output) = run(command, cwd, env, deadline)
                .await
                .unwrap_or_else(|error| (false, error.message));
            last = SetupResult {
                ok,
                command: command.clone(),
                output,
            };
            if !ok {
                break;
            }
        }
        last
    })
}

async fn run(
    command: &str,
    cwd: &Path,
    env: &BTreeMap<String, String>,
    deadline: Instant,
) -> Result<(bool, String)> {
    let line = if cfg!(windows) {
        shell_command("cmd.exe", command)
    } else {
        CommandLine::new("sh", vec!["-c".to_owned(), command.to_owned()])
    };
    // What a setup starts for the work in the sandbox may stay.
    let scope = ProcessScope::lasting();
    let (name, token) = scope.variable();
    let mut child = line
        .session_command()
        .current_dir(cwd)
        .envs(env)
        .env(name, token)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let ends = [Tail::default(), Tail::default()];
    let mut readers = JoinSet::new();
    if let Some(pipe) = child.stdout.take() {
        readers.spawn(ends[0].clone().read(pipe));
    }
    if let Some(pipe) = child.stderr.take() {
        readers.spawn(ends[1].clone().read(pipe));
    }
    let in_time = tokio::select! {
        exit = child.wait() => Some(exit?.success()),
        () = sleep_until(deadline) => None,
    };
    if in_time.is_none() {
        if let Some(root) = child.id() {
            scope.attach(root);
            kill_process_tree(root, KillSignal::Kill, cfg!(unix));
        }
        child.kill().await?;
    }
    let all = async { while readers.join_next().await.is_some() {} };
    let _ = timeout(DRAIN, all).await;
    readers.shutdown().await;
    let mut parts = ends.map(|end| trim(&end.lock()).to_owned()).to_vec();
    if in_time.is_none() {
        parts.push("(stopped: setup time limit reached)".to_owned());
    }
    parts.retain(|part| !part.is_empty());
    Ok((in_time == Some(true), parts.join("\n")))
}

/// The end of one output, there even when its pipe never closes.
#[derive(Clone, Default)]
struct Tail(Arc<Mutex<String>>);

impl Tail {
    async fn read(self, mut pipe: impl AsyncRead + Unpin) {
        let mut decoder = Utf8Decoder::new();
        let mut buffer = vec![0; 16 * 1024];
        while let Ok(read) = pipe.read(&mut buffer).await
            && read > 0
        {
            let text = decoder.push(&buffer[..read]);
            let mut end = self.lock();
            end.push_str(&text);
            let excess = end.len() - utf16::tail(&end, MAX_OUTPUT_UNITS).len();
            end.drain(..excess);
        }
    }

    fn lock(&self) -> MutexGuard<'_, String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
