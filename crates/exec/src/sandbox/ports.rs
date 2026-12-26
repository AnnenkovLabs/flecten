//! Blocks of ports that sandboxes lease, shared by every project of the user.

use std::fs;
use std::io::{ErrorKind, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener};
use std::path::Path;
use std::time::Duration;

use fl_base::process::{Liveness, liveness};
use fl_base::{BoxFuture, Error, Result};
use serde::{Deserialize, Serialize};

use super::codes;

/// Ports of one sandbox: the first is `FLECTEN_PORT`, the rest follow it.
pub const PORT_BLOCK: u16 = 10;
/// Above common system ports, below the ephemeral ranges of Linux (32768) and Windows (49152).
const RANGE_START: u16 = 4000;
const BLOCKS: u32 = 2800;
const ATTEMPTS: u32 = 128;
/// A lease that another process writes right now looks empty for a moment.
const WRITE_GRACE: Duration = Duration::from_secs(2);
/// Ports in the range that browsers refuse to open.
const BROWSER_BLOCKED: [u16; 14] = [
    4045, 4190, 5060, 5061, 6000, 6566, 6665, 6666, 6667, 6668, 6669, 6679, 6697, 10080,
];

/// The file of a lease, named by the first port of its block.
#[derive(Serialize, Deserialize)]
struct Lease {
    owner: String,
    pid: u32,
}

#[derive(PartialEq)]
enum Holder {
    Ours,
    Other,
    Nobody,
}

/// False for a block with a port that a browser would refuse.
pub fn block_usable(base: u16) -> bool {
    BROWSER_BLOCKED
        .iter()
        .all(|&port| port < base || port >= base + PORT_BLOCK)
}

fn bindable(port: u16, host: IpAddr) -> bool {
    match TcpListener::bind((host, port)) {
        Ok(_) => true,
        // Where the machine lacks an address family nothing can listen on it either.
        Err(error) => !matches!(
            error.kind(),
            ErrorKind::AddrInUse | ErrorKind::PermissionDenied
        ),
    }
}

fn block_free(base: u16) -> bool {
    let hosts = [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
    ];
    let free =
        || (base..base + PORT_BLOCK).all(|port| hosts.iter().all(|&host| bindable(port, host)));
    // A program that starts at this moment holds a copy of every open port until it runs.
    free() || {
        std::thread::sleep(Duration::from_millis(50));
        free()
    }
}

fn read_lease(file: &Path) -> Option<Lease> {
    let lease: Lease = fl_base::json::from_slice(&fs::read(file).ok()?).ok()?;
    (lease.pid > 0).then_some(lease)
}

fn holder(file: &Path, owner: &str) -> Holder {
    if let Some(lease) = read_lease(file) {
        return if lease.owner == owner {
            Holder::Ours
        } else if liveness(lease.pid, None) == Liveness::Dead {
            Holder::Nobody
        } else {
            Holder::Other
        };
    }
    let written = fs::metadata(file).and_then(|info| info.modified());
    match written.map(|at| at.elapsed().unwrap_or_default()) {
        Ok(age) if age < WRITE_GRACE => Holder::Other,
        _ => Holder::Nobody,
    }
}

fn claim(file: &Path, owner: &str) -> Result<bool> {
    let lease = serde_json::to_vec(&Lease {
        owner: owner.to_owned(),
        pid: std::process::id(),
    })?;
    for last_try in [false, true] {
        // Creating the file is the lease: only one process can create it.
        let created = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(file)
            .and_then(|mut file| file.write_all(&lease));
        match created {
            Ok(()) => return Ok(true),
            Err(error) if error.kind() != ErrorKind::AlreadyExists || last_try => break,
            Err(_) => {}
        }
        match holder(file, owner) {
            Holder::Ours => return Ok(fs::write(file, &lease).is_ok()),
            Holder::Other => break,
            Holder::Nobody => drop(fs::remove_file(file)),
        }
    }
    Ok(false)
}

/// Leases a block of ports for a sandbox and returns its first port. The same owner gets the same
/// block again while it is free, so the address of a server survives a restart.
pub fn lease_ports(dir: &Path, owner: &str) -> BoxFuture<'static, Result<u16>> {
    let (dir, owner) = (dir.to_owned(), owner.to_owned());
    fl_base::task::blocking("lease of ports", Box::new(move || lease(&dir, &owner)))
}

fn lease(dir: &Path, owner: &str) -> Result<u16> {
    fs::create_dir_all(dir).map_err(|error| Error::file("create", dir, error))?;
    let [a, b, c, d, ..] = fl_base::hash::sha256(owner.as_bytes());
    let start = u32::from_be_bytes([a, b, c, d]) % BLOCKS;
    for attempt in 0..ATTEMPTS {
        // Below 2800, so it fits.
        let block = ((start + attempt) % BLOCKS) as u16;
        let base = RANGE_START + block * PORT_BLOCK;
        if !block_usable(base) || !claim(&dir.join(base.to_string()), owner)? {
            continue;
        }
        if block_free(base) {
            return Ok(base);
        }
        release_ports(dir, base, owner);
    }
    Err(Error::new(
        codes::PORTS_EXHAUSTED,
        "No free block of ports for a sandbox.",
    ))
}

/// Gives a block back. A block that someone else has leased since then stays theirs.
pub fn release_ports(dir: &Path, base: u16, owner: &str) {
    let file = dir.join(base.to_string());
    if holder(&file, owner) == Holder::Ours {
        let _ = fs::remove_file(file);
    }
}
