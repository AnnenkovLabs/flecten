//! One migration of a root at a time. The lock is a hard link to a file that is written already,
//! so it never appears half written, and it is taken over from a process that died.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use fl_base::fs::sync_directory;
use fl_base::process::{Liveness, liveness, program, start_time};
use fl_base::{Error, Result, codes, hash};
use serde::{Deserialize, Serialize};

use super::files::{durable_write, ensure_directory, read_json};
use super::state::Paths;

const MAX_RECOVERY: usize = 16;
/// Another process usually needs the lock only to look at a shared folder.
const WAIT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(50);

/// The locks of this process. A restarted container gives the same pid again, so the pid alone
/// does not tell whose lock it is.
static HELD: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

fn held() -> MutexGuard<'static, HashSet<String>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Holder {
    pid: u32,
    token: String,
    /// When the process started, so that the next owner of its pid is not taken for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<String>,
}

impl Holder {
    fn is_running(&self) -> bool {
        if self.pid == std::process::id() {
            return held().contains(&self.token);
        }
        if liveness(self.pid, self.start.as_deref()) == Liveness::Dead {
            return false;
        }
        // A core before this field: its pid counts only while an agent has it.
        self.start.is_some() || program(self.pid).is_none_or(|program| is_agent(&program))
    }
}

/// The programs that ran the former core: the shipped agent, or Bun from the sources.
fn is_agent(program: &Path) -> bool {
    let stem = program
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    matches!(stem.as_str(), "flecten-agent" | "bun")
}

/// Nobody else migrates the root until this is dropped.
pub struct RootLock {
    path: PathBuf,
    temporary: PathBuf,
    token: String,
}

impl RootLock {
    pub fn take(root: &Path) -> Result<Self> {
        let paths = Paths::of(root, 0);
        ensure_directory(&paths.transaction)?;
        let holder = Holder {
            pid: std::process::id(),
            token: hash::uuid(),
            start: start_time(std::process::id()),
        };
        held().insert(holder.token.clone());
        let lock = Self {
            temporary: paths
                .transaction
                .join(format!("engine.lock.{}", holder.token)),
            path: paths.lock,
            token: holder.token.clone(),
        };
        durable_write(&lock.temporary, &serde_json::to_string(&holder)?)?;
        let deadline = Instant::now() + WAIT;
        while !lock.acquire(&lock.path, 0)? {
            if Instant::now() >= deadline {
                return Err(Error::invalid(format!(
                    "Storage migration is already running at {}. Close its other window and retry.",
                    lock.path.display()
                )));
            }
            std::thread::sleep(POLL);
        }
        Ok(lock)
    }

    /// False while a running process holds `path`.
    fn acquire(&self, path: &Path, depth: usize) -> Result<bool> {
        if depth > MAX_RECOVERY {
            return Err(Error::invalid(format!(
                "Repeated interrupted lock recovery at {}. Close other app windows and retry.",
                path.display()
            )));
        }
        loop {
            if self.publish(path)? {
                return Ok(true);
            }
            let previous = holder_at(path)?;
            if previous.as_ref().is_some_and(Holder::is_running) {
                return Ok(false);
            }
            // Those that take over from the same dead holder go one after another, so a slow one
            // never removes the lock of the next live holder.
            let token = previous.as_ref().map_or("broken", |holder| &holder.token);
            let key = hash::sha256_hex(format!("{}:{token}", path.display()).as_bytes());
            let reaper = path.with_file_name(format!("reaper-{}.lock", &key[..24]));
            if !self.acquire(&reaper, depth + 1)? {
                return Ok(false);
            }
            let taken = self.take_over(path, previous.as_ref());
            self.release(&reaper);
            if let Some(taken) = taken? {
                return Ok(taken);
            }
        }
    }

    /// Nothing when somebody else changed the lock in between.
    fn take_over(&self, path: &Path, previous: Option<&Holder>) -> Result<Option<bool>> {
        let current = holder_at(path)?;
        if current.as_ref().is_some_and(Holder::is_running) {
            return Ok(Some(false));
        }
        if current.as_ref() != previous {
            return Ok(None);
        }
        remove(path)?;
        Ok(self.publish(path)?.then_some(true))
    }

    fn publish(&self, path: &Path) -> Result<bool> {
        match fs::hard_link(&self.temporary, path) {
            Ok(()) => sync_folder(path).map(|()| true),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(Error::file("lock", path, error)),
        }
    }

    fn release(&self, path: &Path) {
        if holder_at(path)
            .is_ok_and(|holder| holder.is_some_and(|holder| holder.token == self.token))
        {
            // A lock that stays is taken over later, because its holder is gone.
            let _ = remove(path);
        }
    }
}

impl Drop for RootLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temporary);
        self.release(&self.path);
        held().remove(&self.token);
    }
}

fn sync_folder(path: &Path) -> Result<()> {
    path.parent().map_or(Ok(()), sync_directory)
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(Error::file("remove", path, error))
        }
        _ => sync_folder(path),
    }
}

/// The holder in a lock file; nothing when the file is gone or names nobody.
fn holder_at(path: &Path) -> Result<Option<Holder>> {
    match read_json(path) {
        Ok(value) => Ok(value.and_then(|value| fl_base::json::from_value(value).ok())),
        Err(error) if error.code == codes::INVALID_JSON => Ok(None),
        Err(error) => Err(error),
    }
}

/// Fails while a core of this or the former version works in one of the stores.
pub fn assert_no_active_core(root: &Path) -> Result<()> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Core {
        pid: u32,
        start_time: Option<String>,
    }
    // A lock with the pid of this process was left by an earlier one: no core is open here yet.
    let is_running = |core: &Core| {
        ![0, std::process::id()].contains(&core.pid)
            && liveness(core.pid, core.start_time.as_deref()) != Liveness::Dead
    };
    let paths = Paths::of(root, 0);
    for store in [&paths.current, &paths.legacy] {
        if !super::files::info(store)?.is_some_and(|info| info.is_dir()) {
            continue;
        }
        let holder = match read_json(&store.join("sidecar.lock")) {
            Err(error) if error.code == codes::INVALID_JSON => None,
            holder => holder?,
        };
        let core = holder.and_then(|value| fl_base::json::from_value::<Core>(value).ok());
        if let Some(Core { pid, .. }) = core.filter(is_running) {
            return Err(Error::invalid(format!(
                "A core is still using {} (process {pid}). Close its Flecten or Liquid window, then retry migration. No storage was replaced.",
                store.display()
            )));
        }
    }
    Ok(())
}
