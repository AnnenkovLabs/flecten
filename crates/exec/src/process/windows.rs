//! The process table of Windows, asked from PowerShell: CIM gives typed numbers, while the text of
//! `tasklist` and `netstat` depends on the language of the system.
#![cfg_attr(not(windows), allow(dead_code))]

use std::num::{NonZeroU16, NonZeroU32};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use fl_base::strings::{lossy, one_line};
use fl_base::{BoxFuture, Error, Result, utf16};
use futures_util::FutureExt;
use futures_util::future::Shared;
use serde::Deserialize;

use super::{CommandLine, ProcessEntry, ProcessUsage};

const QUERY_TIMEOUT: Duration = Duration::from_secs(15);
const QUERY_ATTEMPTS: u32 = 2;
const MAX_ERROR_UNITS: usize = 240;

/// State 2 of a TCP connection is listening; a UDP endpoint has no such state.
const QUERY: &str = r"
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch {}
$processes = @(
  foreach ($p in @(Get-CimInstance -ClassName Win32_Process -Property ProcessId,ParentProcessId,WorkingSetSize -Filter 'ProcessId > 0')) {
    if ($null -ne $p) {
      [pscustomobject]@{ ProcessId = [long]$p.ProcessId; ParentProcessId = [long]$p.ParentProcessId; WorkingSetSize = [long]$p.WorkingSetSize }
    }
  }
)
$ports = @(
  foreach ($c in @(Get-CimInstance -Namespace root/StandardCimv2 -ClassName MSFT_NetTCPConnection -Property OwningProcess,LocalPort,State -Filter 'State = 2 AND LocalPort > 0')) {
    if ($null -ne $c) {
      [pscustomobject]@{ OwningProcess = [long]$c.OwningProcess; LocalPort = [int]$c.LocalPort }
    }
  }
  foreach ($u in @(Get-CimInstance -Namespace root/StandardCimv2 -ClassName MSFT_NetUDPEndpoint -Property OwningProcess,LocalPort -Filter 'LocalPort > 0')) {
    if ($null -ne $u) {
      [pscustomobject]@{ OwningProcess = [long]$u.OwningProcess; LocalPort = [int]$u.LocalPort }
    }
  }
)
[pscustomobject]@{ Processes = $processes; Ports = $ports } | ConvertTo-Json -Depth 4 -Compress
";

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Answer {
    processes: Vec<ProcessRow>,
    ports: Vec<PortRow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ProcessRow {
    process_id: NonZeroU32,
    parent_process_id: u32,
    working_set_size: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PortRow {
    owning_process: u32,
    local_port: NonZeroU16,
}

/// The processes and the open ports of the system at one moment.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub processes: Vec<ProcessEntry>,
    /// Process and port.
    pub ports: Vec<(u32, u16)>,
}

impl Snapshot {
    fn parse(output: &str) -> Result<Self> {
        let answer: Answer = fl_base::json::from_str(output.trim())?;
        Ok(Self {
            processes: answer
                .processes
                .into_iter()
                .map(|row| ProcessEntry {
                    pid: row.process_id.get(),
                    parent: row.parent_process_id,
                    // A session of Windows is a logon, not a group of processes.
                    session: 0,
                    started: 0,
                    memory_bytes: row.working_set_size,
                })
                .collect(),
            ports: answer
                .ports
                .into_iter()
                .map(|row| (row.owning_process, row.local_port.get()))
                .collect(),
        })
    }

    pub(super) fn usage(&self, pids: &[u32]) -> ProcessUsage {
        let mut usage = ProcessUsage::default();
        for process in &self.processes {
            if pids.contains(&process.pid) {
                usage.count += 1;
                usage.memory_bytes += process.memory_bytes;
            }
        }
        for (pid, port) in &self.ports {
            if pids.contains(pid) && !usage.ports.contains(port) {
                usage.ports.push(*port);
            }
        }
        usage
    }
}

/// The folder of Windows itself.
pub(super) fn system_root() -> Option<String> {
    fl_base::env::text("SystemRoot").or_else(|| fl_base::env::text("WINDIR"))
}

fn query_command(system_root: Option<&str>) -> CommandLine {
    let program = system_root.map_or_else(
        || "powershell.exe".to_owned(),
        |root| format!("{root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"),
    );
    // Without `-InputFormat None` Windows PowerShell 5.1 hangs when it has no console for input.
    let args = [
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-InputFormat",
        "None",
        "-Command",
        QUERY,
    ];
    CommandLine::new(program, args.map(str::to_owned).to_vec())
}

struct Reply {
    stdout: String,
    stderr: String,
    code: i32,
}

/// Runs the query; nothing when it took longer than allowed.
type Run<'a> =
    &'a (dyn Fn(CommandLine, Duration) -> BoxFuture<'static, Result<Option<Reply>>> + Sync);

fn run(command: CommandLine, limit: Duration) -> BoxFuture<'static, Result<Option<Reply>>> {
    Box::pin(async move {
        let output = command
            .command()
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output();
        let Ok(output) = tokio::time::timeout(limit, output).await else {
            return Ok(None);
        };
        let output = output?;
        Ok(Some(Reply {
            stdout: lossy(output.stdout),
            stderr: lossy(output.stderr),
            code: output.status.code().unwrap_or(-1),
        }))
    })
}

async fn query(run: Run<'_>, limit: Duration) -> Result<Snapshot> {
    for _ in 0..QUERY_ATTEMPTS {
        let command = query_command(system_root().as_deref());
        let Some(reply) = run(command, limit).await? else {
            continue;
        };
        if reply.code == 0 {
            return Snapshot::parse(&reply.stdout);
        }
        let detail = one_line(&reply.stderr);
        let detail = utf16::head(&detail, MAX_ERROR_UNITS);
        let separator = if detail.is_empty() { "" } else { ": " };
        return Err(Error::internal(format!(
            "Windows resource query failed ({}){separator}{detail}",
            reply.code
        )));
    }
    Err(Error::internal(format!(
        "Windows resource query timed out after {} ms",
        limit.as_millis()
    )))
}

type Pending = Shared<BoxFuture<'static, Result<Arc<Snapshot>>>>;

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

/// Monitors that ask at the same time share one query.
pub(super) fn shared_snapshot() -> Pending {
    let mut pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(running) = pending.as_ref().filter(|query| query.peek().is_none()) {
        return running.clone();
    }
    let work = fl_base::task::detached(
        "windows process query",
        Box::pin(async { query(&run, QUERY_TIMEOUT).await.map(Arc::new) }),
    );
    pending.insert(work.shared()).clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    const ANSWER: &str = r#"
        {"Processes":[{"ProcessId":10,"ParentProcessId":1,"WorkingSetSize":4096},
        {"ProcessId":11,"ParentProcessId":10,"WorkingSetSize":8192}],
        "Ports":[{"OwningProcess":11,"LocalPort":3000},{"OwningProcess":11,"LocalPort":3000},
        {"OwningProcess":12,"LocalPort":80}]}"#;

    #[test]
    fn reads_the_answer_and_refuses_impossible_numbers() {
        let snapshot = Snapshot::parse(ANSWER).unwrap();
        assert_eq!(snapshot.processes[1].parent, 10);
        assert_eq!(
            snapshot.usage(&[10, 11]),
            ProcessUsage {
                count: 2,
                memory_bytes: 12288,
                ports: vec![3000],
            }
        );
        for bad in [
            r#"{"Processes":[{"ProcessId":0,"ParentProcessId":1,"WorkingSetSize":1}],"Ports":[]}"#,
            r#"{"Processes":[],"Ports":[{"OwningProcess":1,"LocalPort":70000}]}"#,
            r#"{"Processes":[]}"#,
            "",
        ] {
            assert!(Snapshot::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn asks_the_powershell_of_the_system_without_reading_input() {
        let command = query_command(Some("C:\\Windows"));
        assert_eq!(
            command.program,
            "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"
        );
        assert_eq!(command.args[3..5], ["-InputFormat", "None"]);
        assert!(command.args[6].contains("ConvertTo-Json -Depth 4 -Compress"));
        assert_eq!(query_command(None).program, "powershell.exe");
    }

    #[tokio::test]
    async fn asks_again_only_after_a_timeout() {
        let calls = AtomicU32::new(0);
        let limit = Duration::from_millis(5);
        let reply = |code, stdout: &str, stderr: &str| {
            let reply = Reply {
                stdout: stdout.to_owned(),
                stderr: stderr.to_owned(),
                code,
            };
            Box::pin(async move { Ok(Some(reply)) }) as BoxFuture<'static, _>
        };
        let late = |_, _| match calls.fetch_add(1, Ordering::Relaxed) {
            0 => Box::pin(async { Ok(None) }),
            _ => reply(0, ANSWER, ""),
        };
        assert_eq!(query(&late, limit).await.unwrap().processes.len(), 2);

        let never = |_, _| Box::pin(async { Ok(None) }) as BoxFuture<'static, _>;
        let error = query(&never, limit).await.unwrap_err();
        assert_eq!(error.message, "Windows resource query timed out after 5 ms");

        calls.store(0, Ordering::Relaxed);
        let broken = |_, _| {
            calls.fetch_add(1, Ordering::Relaxed);
            reply(1, "", " access \r\n denied ")
        };
        let error = query(&broken, limit).await.unwrap_err();
        assert_eq!(
            error.message,
            "Windows resource query failed (1): access denied"
        );
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
}
