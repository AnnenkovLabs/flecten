//! Keeps this computer from falling asleep while agents work.

use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, env, task};
use fl_daemon_core::WorkspaceRegistry;
use fl_ports::{Awake, OnDrop};
use tokio::process::{Child, Command};
use tokio::sync::oneshot;
use tokio::time::{Instant, interval, sleep_until, timeout};

/// A refusal (no login session, no permission) ends the helper at once.
const REFUSAL: Duration = Duration::from_millis(300);
const CHECK: Duration = Duration::from_secs(30);
const LINGER: Duration = Duration::from_secs(60);

/// The helper of this system. It ends with this process, and `seconds` ends the hold by itself,
/// even when nothing is left to release it.
fn inhibitor(seconds: Option<u64>) -> Option<(&'static str, Vec<String>)> {
    let own = std::process::id();
    let owned = |args: &[&str]| args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    if cfg!(target_os = "linux") {
        let mut args = owned(&[
            "--what=sleep:idle",
            "--mode=block",
            "--who=Flecten",
            "--why=Agents are working",
        ]);
        if let Some(seconds) = seconds {
            args.extend(["timeout".to_owned(), seconds.to_string()]);
        }
        args.extend(owned(&["tail", &format!("--pid={own}"), "-f", "/dev/null"]));
        Some(("systemd-inhibit", args))
    } else if cfg!(target_os = "macos") {
        let mut args = owned(&["-i"]);
        if let Some(seconds) = seconds {
            args.extend(["-t".to_owned(), seconds.to_string()]);
        }
        args.extend(["-w".to_owned(), own.to_string()]);
        Some(("caffeinate", args))
    } else if cfg!(windows) {
        let script = format!(
            "Add-Type -Namespace Flecten -Name Power -MemberDefinition '[DllImport(\"kernel32.dll\")] public static extern uint SetThreadExecutionState(uint flags);'; [Flecten.Power]::SetThreadExecutionState(2147483649); Wait-Process -Id {own}"
        );
        let mut args = owned(&["-NoProfile", "-NonInteractive", "-Command"]);
        args.push(script);
        Some(("powershell.exe", args))
    } else {
        None
    }
}

fn start(seconds: Option<u64>) -> Option<Child> {
    let (program, args) = inhibitor(seconds)?;
    let mut command = Command::new(env::which(program)?);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command.spawn().ok()
}

/// Ends the helper together with what it started.
async fn end(mut child: Child) {
    #[cfg(unix)]
    if let Some(group) = child
        .id()
        .and_then(|pid| rustix::process::Pid::from_raw(i32::try_from(pid).ok()?))
    {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::TERM);
    }
    #[cfg(windows)]
    let _ = child.start_kill();
    let _ = child.wait().await;
}

/// Holds the computer awake until the handle is dropped or `duration` is over.
fn hold(duration: Duration) -> BoxFuture<'static, Option<OnDrop>> {
    Box::pin(async move {
        let seconds = duration.as_millis().div_ceil(1000);
        let mut child = start(Some(u64::try_from(seconds).unwrap_or(u64::MAX)))?;
        if timeout(REFUSAL, child.wait()).await.is_ok() {
            return None;
        }
        let (release, released) = oneshot::channel::<()>();
        task::spawn(
            "stay awake",
            Box::pin(async move {
                let _ = timeout(duration, released).await;
                end(child).await;
            }),
        );
        Some(OnDrop::new(Box::new(move || drop(release))))
    })
}

/// The `Awake` of this computer.
pub struct SystemAwake;

impl Awake for SystemAwake {
    fn hold(&self, duration: Duration) -> BoxFuture<'static, Option<OnDrop>> {
        hold(duration)
    }
}

/// Holds it awake while some runtime is at work, until `stop`.
pub(crate) fn keep_awake(registry: Arc<WorkspaceRegistry>, stop: Abort) {
    if inhibitor(None)
        .and_then(|(program, _)| env::which(program))
        .is_none()
    {
        return;
    }
    let work = async move {
        let mut ticks = interval(CHECK);
        let mut child: Option<Child> = None;
        let mut release = Instant::now();
        loop {
            tokio::select! {
                _ = stop.cancelled() => break,
                () = sleep_until(release), if child.is_some() => {
                    if let Some(child) = child.take() {
                        end(child).await;
                    }
                }
                _ = ticks.tick() => {
                    if !registry.busy().await {
                        continue;
                    }
                    release = Instant::now() + LINGER;
                    if child.as_mut().is_none_or(|child| !matches!(child.try_wait(), Ok(None))) {
                        child = start(None);
                    }
                }
            }
        }
        if let Some(child) = child {
            end(child).await;
        }
    };
    task::spawn("keep awake", Box::pin(work));
}
