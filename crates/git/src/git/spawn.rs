//! One process in its own group, stopped on a signal, a timeout or when it is given up on.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use fl_base::foreign_git::{check_git_trust, untrusted_git_variables};
use fl_base::{Code, codes, process, strings};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio::time::{Instant, sleep_until};

use super::lines::LineReader;
use super::{CommandResult, RunOptions};

const DEFAULT_ENV: [(&str, &str); 6] = [
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GH_PROMPT_DISABLED", "1"),
    ("GH_NO_UPDATE_NOTIFIER", "1"),
    ("NO_COLOR", "1"),
    ("LC_ALL", "C.UTF-8"),
];
const KILL_AFTER: Duration = Duration::from_millis(1500);

/// How long output may still arrive after the program has ended.
const DRAIN: Duration = Duration::from_secs(1);

fn failed(stderr: String, missing: bool) -> CommandResult {
    CommandResult {
        code: 127,
        stderr,
        missing,
        ..CommandResult::default()
    }
}

/// Ends the whole process group when a run is given up on.
struct Group(Option<u32>);

impl Group {
    fn signal(&self, force: bool) {
        #[cfg(unix)]
        if let Some(pid) = self
            .0
            .and_then(|pid| rustix::process::Pid::from_raw(pid as i32))
        {
            use rustix::process::{Signal, kill_process_group};
            // It may have ended already.
            let _ = kill_process_group(pid, if force { Signal::KILL } else { Signal::TERM });
        }
        #[cfg(not(unix))]
        let _ = force;
    }
}

fn stop(group: &Group, child: &mut Child, force: bool) {
    group.signal(force);
    if cfg!(not(unix)) {
        let _ = child.start_kill();
    }
}

pub(super) async fn execute(
    binary: PathBuf,
    cwd: &Path,
    args: &[&str],
    options: &RunOptions,
) -> CommandResult {
    if options.signal.is_aborted() {
        let mut result = failed("Operation cancelled.".into(), false);
        result.stopped = Some(codes::CANCELLED);
        return result;
    }
    // `gh` runs git too.
    if let Err(error) = check_git_trust() {
        return failed(error.message, false);
    }
    let mut command = Command::new(&binary);
    command
        .args(args)
        .current_dir(cwd)
        .envs(DEFAULT_ENV)
        .envs(untrusted_git_variables(&|name| std::env::var_os(name)))
        .envs(options.env.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let missing = error.kind() == ErrorKind::NotFound && cwd.exists();
            return failed(error.to_string(), missing);
        }
    };
    let (Some(mut out), Some(mut err)) = (child.stdout.take(), child.stderr.take()) else {
        return failed("The pipes of a new process are missing.".into(), false);
    };
    let mut group = Group(child.id());
    let pipe = child.stdin.take();
    let input = options.input.clone().unwrap_or_default();
    let feed = async move {
        if let Some(pipe) = pipe {
            process::feed(pipe, input).await;
        }
    };
    tokio::pin!(feed);
    let max = options.max_bytes;
    let mut out_lines = LineReader::new(options.on_line.clone(), max);
    let mut err_lines = LineReader::new(options.on_line.clone(), max);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let (mut out_chunk, mut err_chunk) = (vec![0; 16 * 1024], vec![0; 16 * 1024]);
    let (mut reads_out, mut reads_err, mut feeds) = (true, true, true);
    let mut truncated = false;
    let mut status = None;
    let mut stopped: Option<Code> = None;
    let mut kill_at: Option<Instant> = None;
    let mut drain_at: Option<Instant> = None;
    let deadline = sleep_until(Instant::now() + options.timeout);
    tokio::pin!(deadline);
    let cancelled = options.signal.cancelled();
    tokio::pin!(cancelled);
    while status.is_none() || reads_out || reads_err {
        tokio::select! {
            read = out.read(&mut out_chunk), if reads_out => match read {
                Ok(count) if count > 0 => {
                    let chunk = &out_chunk[..count];
                    out_lines.push(chunk);
                    let keep = count.min(max.saturating_sub(stdout.len()));
                    truncated |= keep < count;
                    stdout.extend_from_slice(&chunk[..keep]);
                }
                _ => reads_out = false,
            },
            read = err.read(&mut err_chunk), if reads_err => match read {
                Ok(count) if count > 0 => {
                    err_lines.push(&err_chunk[..count]);
                    stderr.extend_from_slice(&err_chunk[..count]);
                    if stderr.len() > max {
                        truncated = true;
                        stderr.drain(..stderr.len() - max);
                    }
                }
                _ => reads_err = false,
            },
            () = &mut feed, if feeds => feeds = false,
            exit = child.wait(), if status.is_none() => {
                status = Some(exit.ok().and_then(|status| status.code()).unwrap_or(1));
                drain_at = Some(Instant::now() + DRAIN);
            }
            _ = &mut cancelled, if stopped.is_none() => {
                stopped = Some(codes::CANCELLED);
                stop(&group, &mut child, false);
                kill_at = Some(Instant::now() + KILL_AFTER);
            }
            () = &mut deadline, if stopped.is_none() && status.is_none() => {
                stopped = Some(codes::TIMEOUT);
                stop(&group, &mut child, false);
                kill_at = Some(Instant::now() + KILL_AFTER);
            }
            () = sleep_until(kill_at.unwrap_or_else(Instant::now)), if kill_at.is_some() => {
                kill_at = None;
                stop(&group, &mut child, true);
            }
            // A process left behind by a hook keeps the pipes open for as long as it runs.
            () = sleep_until(drain_at.unwrap_or_else(Instant::now)), if drain_at.is_some() => break,
        }
    }
    group.0 = None;
    out_lines.finish();
    err_lines.finish();
    let code = status.unwrap_or(1);
    let reason = stopped.map(|why| {
        if why == codes::TIMEOUT {
            "Operation timed out."
        } else {
            "Operation cancelled."
        }
    });
    CommandResult {
        ok: code == 0 && stopped.is_none(),
        code,
        stdout: strings::lossy(stdout),
        stderr: reason.map_or_else(|| strings::lossy(stderr), str::to_owned),
        truncated,
        missing: false,
        stopped,
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.signal(false);
    }
}
