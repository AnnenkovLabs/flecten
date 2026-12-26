//! TCP ports of this user that answer on loopback.

use fl_base::BoxFuture;
use serde::{Deserialize, Serialize};

/// A port with the program that owns it and its working folder, when the system tells.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListeningPort {
    pub port: u16,
    pub program: Option<String>,
    pub cwd: Option<String>,
}

#[cfg(target_os = "linux")]
/// `/proc/net/tcp` writes addresses as little-endian hex words.
fn reachable(address: &str) -> bool {
    const MAPPED: &str = "0000000000000000FFFF0000";
    if address.len() == 8 {
        return address == "00000000" || address.ends_with("7F");
    }
    if let Some(v4) = address.strip_prefix(MAPPED) {
        return reachable(v4);
    }
    address == "00000000000000000000000000000000" || address == "00000000000000000000000001000000"
}

#[cfg(target_os = "linux")]
fn read() -> Vec<ListeningPort> {
    use std::collections::{BTreeMap, HashMap};
    use std::fs;

    const LISTEN: &str = "0A";
    let uid = rustix::process::getuid().as_raw().to_string();
    let mut inodes = HashMap::new();
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let text = fs::read_to_string(table).unwrap_or_default();
        for line in text.lines().skip(1) {
            let field: Vec<&str> = line.split_whitespace().collect();
            let (Some(local), Some(state), Some(owner), Some(inode)) =
                (field.get(1), field.get(3), field.get(7), field.get(9))
            else {
                continue;
            };
            let Some((address, port)) = local.split_once(':') else {
                continue;
            };
            if *state != LISTEN || *owner != uid || !reachable(address) {
                continue;
            }
            if let Ok(port) = u16::from_str_radix(port, 16) {
                inodes.insert(format!("socket:[{inode}]"), port);
            }
        }
    }
    let mut found: BTreeMap<u16, ListeningPort> = inodes
        .values()
        .map(|port| {
            let entry = ListeningPort {
                port: *port,
                program: None,
                cwd: None,
            };
            (*port, entry)
        })
        .collect();
    for process in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let folder = process.path();
        if process
            .file_name()
            .to_string_lossy()
            .parse::<u32>()
            .is_err()
        {
            continue;
        }
        for fd in fs::read_dir(folder.join("fd"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let Ok(target) = fs::read_link(fd.path()) else {
                continue;
            };
            let Some(port) = target.to_str().and_then(|target| inodes.get(target)) else {
                continue;
            };
            let Some(entry) = found.get_mut(port).filter(|entry| entry.program.is_none()) else {
                continue;
            };
            let name = fs::read_to_string(folder.join("comm")).unwrap_or_default();
            let name = name.trim();
            entry.program = (!name.is_empty()).then(|| name.to_owned());
            entry.cwd = fs::read_link(folder.join("cwd"))
                .ok()
                .map(|cwd| cwd.to_string_lossy().into_owned());
        }
    }
    found.into_values().collect()
}

/// `lsof -F` prints one field per line: `c` command, `n` address of one socket.
#[cfg(target_os = "macos")]
fn read() -> Vec<ListeningPort> {
    let user = rustix::process::getuid().as_raw().to_string();
    let output = std::process::Command::new("lsof")
        .args([
            "-nP",
            "-a",
            "-u",
            &user,
            "-iTCP",
            "-sTCP:LISTEN",
            "-F",
            "cn",
        ])
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    let mut found = std::collections::BTreeMap::new();
    let mut program = None;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if let Some(name) = line.strip_prefix('c') {
            program = (!name.is_empty()).then(|| name.to_owned());
        }
        let Some((host, port)) = line
            .strip_prefix('n')
            .and_then(|rest| rest.rsplit_once(':'))
        else {
            continue;
        };
        let port: u16 = port.parse().unwrap_or(0);
        if port > 0 && ["*", "127.0.0.1", "[::1]"].contains(&host) {
            let entry = ListeningPort {
                port,
                program: program.clone(),
                cwd: None,
            };
            found.insert(port, entry);
        }
    }
    found.into_values().collect()
}

/// ponytail: no list on Windows; `netstat -ano` plus a process lookup when it is asked for.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn read() -> Vec<ListeningPort> {
    Vec::new()
}

/// The listening ports, at most 500, lowest first.
pub fn listening() -> BoxFuture<'static, Vec<ListeningPort>> {
    let work = fl_base::task::blocking(
        "port list",
        Box::new(|| {
            let mut ports = read();
            ports.sort_by_key(|entry| entry.port);
            ports.truncate(500);
            Ok(ports)
        }),
    );
    Box::pin(async move {
        let limit = std::time::Duration::from_secs(10);
        match tokio::time::timeout(limit, work).await {
            Ok(Ok(ports)) => ports,
            _ => Vec::new(),
        }
    })
}
