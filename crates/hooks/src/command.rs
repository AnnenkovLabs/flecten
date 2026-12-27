//! A hook that is a shell command: JSON on stdin, answer on stdout.

use std::collections::BTreeMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use fl_base::Abort;
use fl_events::hooks::HookName;
use fl_exec::{
    ProcessExit, ProcessScope, build_environment, default_terminal_settings, kill_process_tree,
    shell_command,
};
use fl_ports::KillSignal;
use fl_proto::hooks::HookConfiguration;
use futures_util::FutureExt;
use futures_util::future::FusedFuture;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use crate::capture::{Captured, Collected, timeout};

/// How long output is read after the tree was killed: a process that escaped may hold the pipes.
const DRAIN: Duration = Duration::from_millis(500);

/// The process tree of a running hook; it is killed once, at the latest when dropped.
struct Tree(AtomicU32);

impl Tree {
    fn kill(&self) {
        let root = self.0.swap(0, Ordering::SeqCst);
        if root != 0 {
            kill_process_tree(root, KillSignal::Kill, cfg!(unix));
        }
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        self.kill();
    }
}

async fn collect(stream: Option<impl AsyncRead + Unpin>, into: &mut Collected, tree: &Tree) {
    let Some(mut stream) = stream else { return };
    let mut chunk = [0; 8192];
    while let Ok(read @ 1..) = stream.read(&mut chunk).await {
        if !into.push(&chunk[..read]) {
            tree.kill();
            return;
        }
    }
}

pub(crate) async fn run(
    hook: &HookConfiguration,
    event: HookName,
    body: String,
    cwd: &str,
    signal: &Abort,
) -> Captured {
    if hook.command.trim().is_empty() {
        return Captured::failed("hook command is empty");
    }
    if signal.check().is_err() {
        return Captured::aborted();
    }
    let shell = default_terminal_settings().shell;
    let explicit: BTreeMap<String, String> = hook
        .env
        .iter()
        .flatten()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let environment = build_environment(cwd, &shell, &explicit, hook.env_allowlist.as_deref());
    let scope = ProcessScope::new();
    let (scope_name, scope_token) = scope.variable();
    let line = shell_command(&shell, &hook.command);
    let mut command = line.session_command();
    command
        .current_dir(cwd)
        .env_clear()
        .envs(environment)
        .envs(line.script_variable())
        .env(scope_name, scope_token)
        .envs([("LIQUID", "1"), ("FLECTEN", "1")])
        .env("FLECTEN_HOOK_EVENT", event.as_str())
        .env("LIQUID_HOOK_EVENT", event.as_str())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return Captured::failed(error.to_string()),
    };
    let tree = Tree(AtomicU32::new(child.id().unwrap_or(0)));
    if let Some(pid) = child.id() {
        scope.attach(pid);
    }

    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (mut out, mut err) = (Collected::default(), Collected::default());
    let (mut timed_out, mut aborted) = (false, false);
    let status = {
        let write = async {
            // A command may end without reading; its exit status stays authoritative.
            if let Some(mut stdin) = stdin {
                let _ = stdin.write_all(format!("{body}\n").as_bytes()).await;
                let _ = stdin.shutdown().await;
            }
        };
        let io = futures_util::future::join3(
            write,
            collect(stdout, &mut out, &tree),
            collect(stderr, &mut err, &tree),
        )
        .fuse();
        tokio::pin!(io);
        let ended = async {
            tokio::select! {
                status = child.wait() => return status,
                () = tokio::time::sleep(timeout(hook)) => timed_out = true,
                _ = signal.cancelled() => aborted = true,
            }
            tree.kill();
            child.wait().await
        };
        tokio::pin!(ended);
        let status = loop {
            tokio::select! {
                status = &mut ended => break status,
                _ = &mut io, if !io.is_terminated() => {}
            }
        };
        tree.kill();
        if !io.is_terminated() {
            let _ = tokio::time::timeout(DRAIN, io).await;
        }
        status
    };
    let exit_code = match status {
        Ok(status) => ProcessExit::from(status).code.unwrap_or(-1),
        Err(error) => return Captured::failed(error.to_string()),
    };
    let mut captured = Captured {
        stdout: out.text(),
        stderr: err.text(),
        exit_code,
        timed_out,
        aborted,
        truncated: false,
        error: None,
    };
    if out.truncated || err.truncated {
        captured.mark_overflow();
    }
    captured
}
