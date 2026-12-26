//! The computer that the vault and the other browsers are on.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fl_base::{Abort, BoxFuture, Result, abortable};
use tokio::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Linux,
    MacOs,
    Windows,
}

impl System {
    /// The one this program runs on.
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }
}

/// One start of a key helper of the system. A secret goes into `input`, never into `args`.
pub struct HelperCall {
    pub program: &'static str,
    pub args: Vec<String>,
    pub input: Option<String>,
    pub timeout: Duration,
}

/// Runs a key helper and gives its output; nothing when it is missing, refuses or takes too long.
pub type RunHelper =
    dyn Fn(HelperCall, Abort) -> BoxFuture<'static, Result<Option<String>>> + Send + Sync;

pub type ReadVariable = dyn Fn(&str) -> Option<String> + Send + Sync;

#[derive(Clone)]
pub struct Host {
    pub home: PathBuf,
    pub system: System,
    /// Reads a variable of the environment.
    pub env: Arc<ReadVariable>,
    pub run: Arc<RunHelper>,
    /// Epoch milliseconds, for the time after which the vault locks itself.
    pub now: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl Host {
    /// This computer.
    pub fn current() -> Self {
        Self {
            home: fl_base::paths::home_dir(),
            system: System::current(),
            env: Arc::new(|name| std::env::var(name).ok()),
            run: Arc::new(run),
            now: Arc::new(fl_base::time::now_ms),
        }
    }

    /// A variable that is set and not empty.
    pub(crate) fn variable(&self, name: &str) -> Option<String> {
        (self.env)(name).filter(|value| !value.is_empty())
    }

    /// Windows data protection of the signed-in user.
    pub(crate) async fn dpapi(
        &self,
        way: Dpapi,
        data: &[u8],
        abort: &Abort,
    ) -> Result<Option<Vec<u8>>> {
        let way = match way {
            Dpapi::Protect => "Protect",
            Dpapi::Unprotect => "Unprotect",
        };
        let script = format!(
            "Add-Type -AssemblyName System.Security; [Convert]::ToBase64String(\
             [Security.Cryptography.ProtectedData]::{way}(\
             [Convert]::FromBase64String([Console]::In.ReadLine()), $null, 'CurrentUser'))"
        );
        let args = ["-NoProfile", "-NonInteractive", "-Command", &script];
        let call = HelperCall {
            program: "powershell.exe",
            args: args.map(str::to_owned).to_vec(),
            input: Some(STANDARD.encode(data) + "\n"),
            timeout: Duration::from_secs(30),
        };
        let output = (self.run)(call, abort.clone()).await?;
        Ok(output.and_then(|output| STANDARD.decode(output.trim()).ok()))
    }
}

pub(crate) enum Dpapi {
    Protect,
    Unprotect,
}

fn run(call: HelperCall, abort: Abort) -> BoxFuture<'static, Result<Option<String>>> {
    let work = Box::pin(async move {
        let done = tokio::time::timeout(call.timeout, output(call)).await;
        Ok(done.ok().flatten())
    });
    abortable(work, &abort)
}

async fn output(call: HelperCall) -> Option<String> {
    let mut command = Command::new(call.program);
    command
        .args(call.args)
        .stdin(if call.input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command.spawn().ok()?;
    if let (Some(pipe), Some(input)) = (child.stdin.take(), call.input) {
        fl_base::process::feed(pipe, input.into_bytes()).await;
    }
    let output = child.wait_with_output().await.ok()?;
    let is_ok = output.status.success();
    is_ok.then(|| fl_base::strings::lossy(output.stdout))
}
