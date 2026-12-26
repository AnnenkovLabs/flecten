use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::lock_file::{clear_stale, create, is_unlockable, replace};
use crate::process::{Liveness, liveness, start_time};
use crate::{BoxFuture, Error, Result, codes, hash, json, strings, time};

const POLL: Duration = Duration::from_millis(100);
const ENDPOINT_PROBE: Duration = Duration::from_millis(300);

/// The locks of this process: a file with its pid and another token was left by an earlier process
/// that had the same pid, as a container restart gives.
static HELD: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// What a lock file says about its owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockHolder {
    pub pid: u32,
    pub token: String,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<u32>,
}

/// Where other processes reach the owner of the lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockEndpoint {
    pub socket: String,
    pub secret: String,
    pub protocol_version: u32,
}

/// Makes this process the only one that works in a folder. The project lock and the single daemon of
/// a profile are the same kind of lock: atomic to take, given back when dropped, and taken from a
/// dead holder at once.
pub struct ProcessLock {
    /// Nothing when the folder could not take a lock file, as on a read-only disk.
    path: Option<PathBuf>,
    holder: LockHolder,
    released: AtomicBool,
}

impl ProcessLock {
    /// Takes the lock file `path`. A live holder gets `wait` to let go, then the result is
    /// `PROJECT_LOCKED` with its pid.
    pub fn acquire(path: &Path, wait: Duration) -> BoxFuture<'static, Result<Self>> {
        let path = path.to_owned();
        Box::pin(async move {
            let holder = LockHolder {
                pid: std::process::id(),
                token: hash::uuid(),
                started_at: time::now_iso(),
                start_time: start_time(std::process::id()),
                socket: None,
                secret: None,
                protocol_version: None,
            };
            // Known before the file exists, so nobody in this process takes it for an old one.
            held().insert(holder.token.clone());
            let mut lock = Self {
                path: Some(path),
                holder,
                released: AtomicBool::new(false),
            };
            match lock.take(wait).await {
                Err(error) if error.io_error().is_some_and(is_unlockable) => lock.path = None,
                result => result?,
            }
            Ok(lock)
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Writes into the lock file where this process can be reached, while it still holds the lock.
    pub fn publish_endpoint(&self, endpoint: LockEndpoint) -> Result<()> {
        let Some(path) = self.owned_path() else {
            return Ok(());
        };
        let next = LockHolder {
            socket: Some(endpoint.socket),
            secret: Some(endpoint.secret),
            protocol_version: Some(endpoint.protocol_version),
            ..self.holder.clone()
        };
        replace(path, &payload(&next)?).map_err(|error| Error::file("write", path, error))
    }

    /// Gives the lock back. A lock that another process holds by now stays.
    pub fn release(&self) {
        if let Some(path) = self.owned_path() {
            let _ = fs::remove_file(path);
        }
        self.released.store(true, Ordering::Release);
        held().remove(&self.holder.token);
    }

    async fn take(&self, wait: Duration) -> Result<()> {
        let Some(path) = self.path.as_deref() else {
            return Ok(());
        };
        let fail = |error| Error::file("lock", path, error);
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory).map_err(fail)?;
        }
        let payload = payload(&self.holder)?;
        let deadline = tokio::time::Instant::now() + wait;
        let mut gone = 0;
        loop {
            if create(path, &payload).map_err(fail)? {
                return Ok(());
            }
            let holder = match state(path) {
                State::Dead => {
                    if !clear_stale(path, &is_dead).map_err(fail)? {
                        // Another process is removing the dead lock right now.
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    continue;
                }
                // Given back a moment ago; a link to nowhere stays that way.
                State::Free if gone < 10 => {
                    gone += 1;
                    continue;
                }
                State::Free => None,
                State::Live(holder) => holder,
            };
            if tokio::time::Instant::now() >= deadline {
                return Err(holder.map_or_else(
                    || locked_by_somebody(path),
                    |holder| Error::project_locked(holder.pid, path),
                ));
            }
            tokio::time::sleep(POLL).await;
        }
    }

    fn owned_path(&self) -> Option<&Path> {
        let path = self
            .path
            .as_deref()
            .filter(|_| !self.released.load(Ordering::Acquire))?;
        (read(path)?.token == self.holder.token).then_some(path)
    }
}

impl Drop for ProcessLock {
    fn drop(&mut self) {
        self.release();
    }
}

/// The live holder of the lock file, or nothing when it is free, dead or this process.
pub fn read_process_lock(path: &Path) -> Option<LockHolder> {
    read(path).filter(|holder| holder.pid != std::process::id() && is_live(holder))
}

fn locked_by_somebody(path: &Path) -> Error {
    let text = format!(
        "project is open in a Flecten process of another user; close it, or delete {} if there is none",
        path.display()
    );
    Error::new(codes::PROJECT_LOCKED, text)
}

fn payload(holder: &LockHolder) -> Result<String> {
    Ok(serde_json::to_string(holder)?)
}

enum State {
    Free,
    Dead,
    /// Without a holder the file belongs to somebody else and cannot be read.
    Live(Option<LockHolder>),
}

fn state(path: &Path) -> State {
    match fs::read(path) {
        // Every lock is written whole, so one that does not parse is no lock of a live process.
        Ok(bytes) => match parse(bytes).filter(is_live) {
            Some(holder) => State::Live(Some(holder)),
            None => State::Dead,
        },
        Err(error) if error.kind() == ErrorKind::NotFound => State::Free,
        Err(_) => State::Live(None),
    }
}

fn is_dead(path: &Path) -> bool {
    matches!(state(path), State::Dead)
}

fn read(path: &Path) -> Option<LockHolder> {
    parse(fs::read(path).ok()?)
}

fn parse(bytes: Vec<u8>) -> Option<LockHolder> {
    json::parse_as(&strings::lossy(bytes)).ok()
}

fn is_live(holder: &LockHolder) -> bool {
    if holder.pid == std::process::id() {
        return held().contains(&holder.token);
    }
    match liveness(holder.pid, holder.start_time.as_deref()) {
        Liveness::Alive => true,
        Liveness::Dead => false,
        // The pid may have gone to another user since. A published endpoint tells who is there.
        Liveness::Foreign => holder.socket.as_deref().is_none_or(answers),
    }
}

/// Whether somebody listens at `address`. Connecting can block, so a thread does it.
fn answers(address: &str) -> bool {
    let address = address.to_owned();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || send.send(connects(&address)));
    receive.recv_timeout(ENDPOINT_PROBE).unwrap_or(false)
}

#[cfg(unix)]
fn connects(address: &str) -> bool {
    std::os::unix::net::UnixStream::connect(address).is_ok()
}

/// A pipe whose instances are all taken (231) has a listener too.
#[cfg(windows)]
fn connects(address: &str) -> bool {
    match fs::OpenOptions::new().read(true).write(true).open(address) {
        Ok(_) => true,
        Err(error) => error.raw_os_error() == Some(231),
    }
}

fn held() -> MutexGuard<'static, BTreeSet<String>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}
