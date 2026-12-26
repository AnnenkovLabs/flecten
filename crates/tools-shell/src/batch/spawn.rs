//! Processes that run a script file, confined like the commands of the session.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use fl_base::js::script_command;
use fl_base::{Abort, Error, Result};
use fl_config::default_terminal_env_allowlist;
use fl_exec::{
    CommandEnd, CommandLine, Environment, ProcessExit, ProcessScope, SandboxKind, detect_sandbox,
    kill_process_tree, sandbox_command, sandbox_temporary_directory,
};
use fl_ports::{KillSignal, OsSandbox, ToolContext};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout};
use tokio::time::{Instant, sleep_until, timeout};

use crate::environment::{
    inherited, owned, picked, scratch_variables, session_variables, with_scratch,
};

/// How long the pipes are read after the end of a script.
const DRAIN: Duration = Duration::from_millis(500);

/// A running script. All its processes end when it is dropped.
pub(super) struct ScriptProcess {
    child: Child,
    root: u32,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
}

impl ScriptProcess {
    /// Starts the script `path`; `extra` goes over its other variables.
    pub fn start(path: &Path, context: &ToolContext, extra: &[(&str, &str)]) -> Result<Self> {
        let helper = script_command(path)?;
        let boundary = context.current_boundary();
        let policy = boundary.sandbox.as_deref();
        let variables = session_variables(context, policy, &[]);
        let mut line = CommandLine::new(
            helper.program.to_string_lossy().into_owned(),
            helper.args.clone(),
        );
        let mut environment = Environment::new();
        if let Some(sandbox) = boundary.os_sandbox.filter(|sandbox| sandbox.enabled) {
            let detection = detect_sandbox();
            if detection.kind == SandboxKind::None {
                return Err(Error::invalid(format!(
                    "OS sandbox unavailable: {}",
                    detection.reason
                )));
            }
            let sandbox = readable(with_scratch(&sandbox, context), &helper.program, &line.args);
            line = sandbox_command(line, &sandbox, &context.cwd, &detection)?;
            environment.extend(owned(picked(&sandbox.env_allowlist)));
            environment.extend(owned(variables));
            if let Some(folder) = sandbox_temporary_directory(&sandbox, &detection) {
                environment.insert("TMPDIR".to_owned(), folder.into());
            }
            if let Some(folder) = &sandbox.temporary_directory {
                environment.insert("FLECTEN_SCRATCH".to_owned(), folder.into());
            }
        } else {
            if policy.is_none() {
                environment = without_policy();
            }
            environment.extend(owned(variables));
            environment.extend(owned(scratch_variables(context)));
        }
        environment.insert("PWD".to_owned(), context.cwd.as_os_str().to_owned());
        let extra = extra.iter();
        environment.extend(extra.map(|&(name, value)| (name.to_owned(), value.into())));

        let scope = ProcessScope::new();
        let (name, token) = scope.variable();
        let mut child = line
            .session_command()
            .current_dir(&context.cwd)
            .env_clear()
            .envs(environment)
            .env(name, token)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        // A child that was never waited for has an id.
        let root = child.id().unwrap_or_default();
        scope.attach(root);
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        let stderr = child.stderr.take();
        Ok(Self {
            child,
            root,
            stdin,
            stdout,
            stderr,
        })
    }

    /// Works on the pipes until the script ends, `deadline` passes or `signal` stops. Whatever the
    /// script started ends with it.
    pub async fn finish(
        &mut self,
        pipes: impl Future<Output = ()>,
        deadline: Instant,
        signal: &Abort,
    ) -> Result<(CommandEnd, ProcessExit)> {
        tokio::pin!(pipes);
        let mut cancelled = signal.cancelled();
        let mut piped = false;
        let mut end = CommandEnd::Finished;
        let exit = loop {
            tokio::select! {
                () = &mut pipes, if !piped => piped = true,
                exit = self.child.wait() => break exit?,
                () = sleep_until(deadline) => end = CommandEnd::TimedOut,
                _ = &mut cancelled => end = CommandEnd::Aborted,
            }
            if end != CommandEnd::Finished {
                self.kill();
                break self.child.wait().await?;
            }
        };
        self.kill();
        if !piped {
            let _ = timeout(DRAIN, pipes).await;
        }
        Ok((end, exit.into()))
    }

    fn kill(&self) {
        kill_process_tree(self.root, KillSignal::Kill, cfg!(unix));
    }
}

impl Drop for ScriptProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Reads a pipe to its end.
pub(super) async fn collect(pipe: Option<impl AsyncRead + Unpin>, into: &mut Vec<u8>) {
    if let Some(mut pipe) = pipe {
        // What came before an error is still the output.
        let _ = pipe.read_to_end(into).await;
    }
}

/// A benchmark compares with agents that get everything.
fn without_policy() -> Environment {
    if fl_base::env::text("FLECTEN_BENCHMARK").as_deref() == Some("1") {
        return inherited();
    }
    owned(picked(&default_terminal_env_allowlist(cfg!(windows)))).collect()
}

/// The confinement with the interpreter and the script open for reading.
fn readable(mut sandbox: OsSandbox, program: &Path, files: &[String]) -> OsSandbox {
    let folder = |path: &Path| path.parent().map(Path::to_path_buf);
    let real = fl_base::paths::real_path(program).ok();
    let files = files
        .iter()
        .map(Path::new)
        .filter(|path| path.is_absolute());
    let folders: Vec<PathBuf> = std::iter::once(program)
        .chain(real.as_deref())
        .chain(files)
        .filter_map(folder)
        .collect();
    for folder in folders {
        if !sandbox.read_only_paths.contains(&folder) {
            sandbox.read_only_paths.push(folder);
        }
    }
    sandbox
}
