use std::collections::BTreeMap;
use std::future::pending;
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;

use fl_base::strings::Utf8Decoder;
use fl_base::time::now_ms;
use fl_base::{BoxFuture, Error, Result};
use fl_events::job::JobStatus;
use fl_ports::{KillSignal, OsSandbox, OutputChannel, TerminalSettings};
use fl_text::AnsiStripper;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Child;
use tokio::time::{sleep, timeout};

use super::super::check_folder;
use super::super::environment::build_environment;
use super::super::shell::{resolve_shell, shell_command};
use super::{EndedBy, Shared, State};
use crate::os_sandbox::{Unmade, detect_sandbox, sandbox_command};
use crate::process::{
    DRAIN, ProcessExit, ProcessScope, ResourceMonitor, kill_process_tree, read_in_order,
    with_resource_limits,
};

const MONITOR_INTERVAL: Duration = Duration::from_millis(25);
const TIMEOUT_GRACE: Duration = Duration::from_millis(500);

impl Shared {
    pub(super) fn spawn(
        &self,
        env: &BTreeMap<String, String>,
        sandbox: Option<&OsSandbox>,
        settings: &TerminalSettings,
    ) -> Result<(Child, u32)> {
        let shell = resolve_shell(&settings.shell)
            .ok_or_else(|| Error::invalid(format!("Shell not found: {}", settings.shell)))?;
        check_folder(&self.cwd)?;
        let cwd = self.cwd.to_string_lossy();
        let env = build_environment(&cwd, &shell, env, Some(&settings.env_allowlist));
        let mut line = shell_command(&shell, &self.command);
        if let Some(policy) = sandbox.filter(|policy| policy.enabled) {
            line = sandbox_command(line, policy, &self.cwd, &detect_sandbox())?;
        }
        let scope = ProcessScope::new();
        let (name, token) = scope.variable();
        let line = with_resource_limits(line, &settings.limits);
        let mut child = line
            .session_command()
            .current_dir(&self.cwd)
            .env_clear()
            .envs(env)
            .envs(line.script_variable())
            .env(name, token)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let Some(root) = child.id() else {
            // Cannot happen before the first wait.
            let _ = child.start_kill();
            return Err(Error::internal("the job has no process id"));
        };
        scope.attach(root);
        self.lock().root = Some(root);
        Ok((child, root))
    }

    pub(super) fn watch_limits(self: &Arc<Self>, root: u32, settings: &TerminalSettings) {
        let job = Arc::downgrade(self);
        let monitor = ResourceMonitor::start(
            root,
            cfg!(unix),
            settings.limits,
            MONITOR_INTERVAL,
            Box::new(move |message| {
                if let Some(job) = job.upgrade() {
                    job.end(EndedBy::Limit(message), KillSignal::Kill);
                }
            }),
        );
        self.lock().monitor = Some(monitor);
    }

    pub(super) async fn run(self: Arc<Self>, mut child: Child, root: u32) {
        let mut pipes: Vec<BoxFuture<'static, ()>> = Vec::new();
        if let Some(pipe) = child.stdout.take() {
            pipes.push(Box::pin(self.clone().read(pipe, OutputChannel::Stdout)));
        }
        if let Some(pipe) = child.stderr.take() {
            pipes.push(Box::pin(self.clone().read(pipe, OutputChannel::Stderr)));
        }
        let mut readers = read_in_order(pipes);
        let exit = tokio::select! {
            exit = child.wait() => exit,
            () = self.limit_time() => return,
        };
        kill_process_tree(root, KillSignal::Kill, cfg!(unix));
        let all = async { while readers.join_next().await.is_some() {} };
        let _ = timeout(DRAIN, all).await;
        readers.shutdown().await;
        if let Some(file) = &self.full_output {
            // The output is worth more than its copy on a full disk.
            let _ = file.close().await;
        }
        self.finish(|state| state.end(exit, self.timeout));
    }

    /// Ends the job after its time. Never resolves: the end of the process ends the wait.
    async fn limit_time(&self) {
        if let Some(limit) = self.timeout {
            sleep(limit).await;
            if self.end(EndedBy::Timeout, KillSignal::Terminate) {
                sleep(TIMEOUT_GRACE).await;
                self.end(EndedBy::Timeout, KillSignal::Kill);
            }
        }
        pending().await
    }

    async fn read(self: Arc<Self>, mut pipe: impl AsyncRead + Unpin, channel: OutputChannel) {
        let mut decoder = Utf8Decoder::without_mark();
        let mut plain = AnsiStripper::default();
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let read = pipe.read(&mut buffer).await.unwrap_or(0);
            let text = if read == 0 {
                decoder.finish()
            } else {
                decoder.push(&buffer[..read])
            };
            if !text.is_empty() {
                if let Some(file) = &self.full_output {
                    let _ = file.write(&text, channel).await;
                }
                let mut state = self.lock();
                if let Some(guard) = &mut state.guard {
                    guard.push(&text, channel);
                }
                if self.ansi {
                    state.log.push(&text);
                } else {
                    state.log.push(&plain.push(&text));
                }
                drop(state);
                if let Some(on_output) = self
                    .on_output
                    .as_ref()
                    .filter(|_| channel == OutputChannel::Stdout)
                {
                    on_output(&text);
                }
            }
            if read == 0 {
                return;
            }
        }
    }

    /// Signals the job for a reason. False when it has ended or nobody watches it any more.
    pub(super) fn end(&self, reason: EndedBy, signal: KillSignal) -> bool {
        let mut state = self.lock();
        let Some(root) = state.root.filter(|_| state.status == JobStatus::Running) else {
            return false;
        };
        if state.detached && reason != EndedBy::User {
            return false;
        }
        // The first reason stays: what follows it is only the forced end.
        state.ended_by.get_or_insert(reason);
        drop(state);
        kill_process_tree(root, signal, cfg!(unix));
        true
    }

    pub(super) fn finish(&self, end: impl FnOnce(&mut State)) {
        let mut state = self.lock();
        if let Some(mut guard) = state.guard.take() {
            state.log.replace(guard.finish());
        }
        if let Some(note) = self.unmade.as_ref().and_then(Unmade::note) {
            state.log.push(&note);
        }
        state.finished_at = Some(now_ms());
        end(&mut state);
        let monitor = state.monitor.take();
        drop(state);
        drop(monitor);
        self.finished.send_replace(true);
        let listeners = self.listeners.take();
        if !listeners.is_empty() {
            let snapshot = self.snapshot();
            for listener in listeners {
                listener(snapshot.clone());
            }
        }
    }
}

impl State {
    fn end(&mut self, exit: std::io::Result<ExitStatus>, limit: Option<Duration>) {
        self.exit = exit.map(ProcessExit::from).unwrap_or_default();
        (self.status, self.error) = match &self.ended_by {
            Some(EndedBy::User) => (JobStatus::Stopped, None),
            Some(EndedBy::Timeout) => {
                let limit = limit.unwrap_or_default().as_millis();
                let error = format!("Job timed out after {limit}ms");
                (JobStatus::Failed, Some(error))
            }
            Some(EndedBy::Limit(message)) => (JobStatus::Failed, Some(message.clone())),
            None if self.exit.code == Some(0) => (JobStatus::Exited, None),
            None => {
                let code = self.exit.code.map(|code| code.to_string());
                let code = code.as_deref().unwrap_or("none");
                let error = format!("Command exited with code {code}");
                (JobStatus::Failed, Some(error))
            }
        };
    }
}
