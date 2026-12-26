//! What the tools of macOS and Windows tell about processes.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(any(all(unix, not(target_os = "linux")), test))]
use super::ProcessEntry;
#[cfg(all(unix, not(target_os = "linux")))]
use super::ProcessUsage;

/// Runs a tool of the system and gives its output, or nothing when it fails or needs more than
/// `limit`.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn tool_output(program: &str, args: &[&str], limit: Duration) -> Option<String> {
    let deadline = Instant::now() + limit;
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, super::HIDDEN_WINDOW);
    let mut child = command.spawn().ok()?;
    let mut pipe = child.stdout.take()?;
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut output = Vec::new();
        let _ = std::io::Read::read_to_end(&mut pipe, &mut output);
        let _ = send.send(output);
    });
    let output = receive.recv_timeout(limit).ok();
    while output.is_some() && Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => {
                return output
                    .filter(|_| status.success())
                    .map(fl_base::strings::lossy);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(2)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

#[cfg(all(unix, not(target_os = "linux")))]
const TOOL_LIMIT: Duration = Duration::from_secs(1);

#[cfg(all(unix, not(target_os = "linux")))]
pub(super) fn list() -> Vec<ProcessEntry> {
    let program = if cfg!(target_os = "macos") {
        "/bin/ps"
    } else {
        "ps"
    };
    let table = tool_output(program, &["-axo", "pid=,ppid=,pgid=,rss="], TOOL_LIMIT);
    parse_table(&table.unwrap_or_default())
}

/// Memory comes from the process list and open ports from `lsof`.
#[cfg(all(unix, not(target_os = "linux")))]
pub(super) fn usage(pids: &[u32], all: &[ProcessEntry]) -> ProcessUsage {
    let selected: Vec<_> = all
        .iter()
        .filter(|entry| pids.contains(&entry.pid))
        .collect();
    let mut ports = Vec::new();
    if !pids.is_empty() {
        let lsof = if cfg!(target_os = "macos") {
            "/usr/sbin/lsof"
        } else {
            "lsof"
        };
        let pids: Vec<String> = pids.iter().map(u32::to_string).collect();
        let pids = pids.join(",");
        let common = ["-nP", "-a", "-p", pids.as_str(), "-Fpn"];
        for kind in [&["-iTCP", "-sTCP:LISTEN"][..], &["-iUDP"][..]] {
            let listing = tool_output(lsof, &[&common[..], kind].concat(), TOOL_LIMIT);
            for port in parse_ports(&listing.unwrap_or_default()) {
                if !ports.contains(&port) {
                    ports.push(port);
                }
            }
        }
    }
    ProcessUsage {
        count: selected.len(),
        memory_bytes: selected.iter().map(|entry| entry.memory_bytes).sum(),
        ports,
    }
}

/// Lines of process, parent, group and resident kilobytes.
#[cfg(any(all(unix, not(target_os = "linux")), test))]
fn parse_table(table: &str) -> Vec<ProcessEntry> {
    table
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            let mut number = || fields.next()?.parse::<u64>().ok();
            let pid = u32::try_from(number()?).ok().filter(|&pid| pid > 0)?;
            Some(ProcessEntry {
                pid,
                parent: u32::try_from(number()?).ok()?,
                session: u32::try_from(number()?).ok()?,
                started: 0,
                memory_bytes: number()?.saturating_mul(1024),
            })
        })
        .collect()
}

/// Local ports in the name fields of `lsof -F`.
#[cfg(any(all(unix, not(target_os = "linux")), test))]
fn parse_ports(listing: &str) -> Vec<u16> {
    let mut ports = Vec::new();
    for name in listing.lines().filter_map(|line| line.strip_prefix('n')) {
        let local = name.split("->").next().unwrap_or_default();
        let port = local.rsplit(':').next().and_then(|port| port.parse().ok());
        if let Some(port) = port.filter(|&port| port > 0 && !ports.contains(&port)) {
            ports.push(port);
        }
    }
    ports
}

#[cfg(test)]
mod tests {
    use super::{ProcessEntry, parse_ports, parse_table};

    #[test]
    fn reads_the_process_table() {
        let table = "  100   1  100  2048\n 101 100 100 0\nbroken 1 1 1\n 5 1\n 0 0 0 0\n";
        let entry = |pid, parent, memory_bytes| ProcessEntry {
            pid,
            parent,
            session: 100,
            started: 0,
            memory_bytes,
        };
        assert_eq!(
            parse_table(table),
            [entry(100, 1, 2048 * 1024), entry(101, 100, 0)]
        );
    }

    #[test]
    fn reads_only_local_ports() {
        let listing = "p12\nn*:3000\nn127.0.0.1:4000->10.0.0.1:443\nn[::1]:3000\nn*:*\nn*:70000\n";
        assert_eq!(parse_ports(listing), [3000, 4000]);
    }

    #[cfg(unix)]
    #[test]
    fn a_tool_that_hangs_or_fails_gives_nothing() {
        use super::tool_output;
        use std::time::Duration;

        let second = Duration::from_secs(5);
        assert_eq!(
            tool_output("echo", &["hi"], second).as_deref(),
            Some("hi\n")
        );
        assert_eq!(tool_output("false", &[], second), None);
        assert_eq!(
            tool_output("sleep", &["9"], Duration::from_millis(50)),
            None
        );
        assert_eq!(tool_output("no-such-tool", &[], second), None);
    }
}
