use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::durable::{create_dir_durable, parent_of};
use super::lock_file::{age, clear_stale, create, is_unlockable};
use crate::process::{Liveness, liveness};
use crate::{
    Abort, BoxFuture, Error, KeyedSerializer, Result, Turn, codes, hash, json, paths, task,
};

/// A lock untouched for this long was left by a process that died.
const STALE: Duration = Duration::from_secs(15);
const HEARTBEAT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(25);
const WAIT: Duration = Duration::from_secs(60);

static QUEUES: LazyLock<KeyedSerializer> = LazyLock::new(KeyedSerializer::new);
static HELD: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Orders the read and the write of one file, inside this process and between processes. The lock
/// is the file `{"pid":1,"createdAt":0}` at the given path, usually `<file>.lock`.
pub struct FileLock {
    /// Nothing when the folder takes no lock files.
    _held: Option<Held>,
    _turn: Turn,
}

struct Held {
    path: PathBuf,
    token: String,
    heartbeat: Option<JoinHandle<()>>,
}

impl FileLock {
    /// Waits for the lock and holds it until it is dropped. A live holder that keeps it for a minute
    /// gives `FILE_LOCKED`; its work is never overtaken.
    pub fn acquire(path: &Path, abort: &Abort) -> BoxFuture<'static, Result<Self>> {
        let path = paths::resolve(path);
        let turn = QUEUES.turn(&key(&path), abort);
        let abort = abort.clone();
        Box::pin(async move {
            let turn = turn.await?;
            Ok(Self {
                _held: Held::take(path, &abort).await?,
                _turn: turn,
            })
        })
    }

    /// Resolves when everybody in this process who asked for the lock so far has let go of it.
    pub fn settled(path: &Path) -> BoxFuture<'static, ()> {
        QUEUES.settled(&key(&paths::resolve(path)))
    }
}

fn key(path: &Path) -> String {
    let canonical = paths::canonical_path(path).unwrap_or_else(|_| path.to_owned());
    canonical.to_string_lossy().into_owned()
}

impl Held {
    async fn take(path: PathBuf, abort: &Abort) -> Result<Option<Self>> {
        if let Err(error) = create_dir_durable(parent_of(&path), None) {
            return if error.io_error().is_some_and(is_unlockable) {
                Ok(None)
            } else {
                Err(error)
            };
        }
        let token = hash::uuid();
        let payload = json!({
            "pid": std::process::id(),
            "createdAt": crate::time::now_ms(),
            "token": token,
        });
        let payload = json::stringify(&payload);
        // Known before the file exists, so nobody in this process takes it for an old one.
        held_tokens().insert(token.clone());
        let mut held = Self {
            path: path.clone(),
            token,
            heartbeat: None,
        };
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            abort.check()?;
            let cleared = match create(&path, &payload) {
                Ok(true) => break,
                Ok(false) if is_stale(&path) => clear_stale(&path, &is_stale),
                Ok(false) => Ok(false),
                Err(error) => Err(error),
            };
            match cleared {
                Ok(true) => continue,
                Ok(false) => {}
                Err(error) if is_unlockable(&error) => return Ok(None),
                Err(error) => return Err(Error::file("lock", &path, error)),
            }
            if tokio::time::Instant::now() >= deadline {
                let text = format!("{} is in use by another Flecten process", path.display());
                return Err(Error::new(codes::FILE_LOCKED, text));
            }
            abort.sleep(POLL).await?;
        }
        held.heartbeat = Some(task::spawn("lock heartbeat", Box::pin(keep_fresh(path))));
        Ok(Some(held))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(heartbeat) = &self.heartbeat {
            heartbeat.abort();
        }
        if token(&read(&self.path)) == Some(&self.token) {
            let _ = fs::remove_file(&self.path);
        }
        held_tokens().remove(&self.token);
    }
}

/// Long work keeps its lock young, so nobody takes it for the lock of a dead process.
async fn keep_fresh(path: PathBuf) {
    loop {
        tokio::time::sleep(HEARTBEAT).await;
        let file = fs::OpenOptions::new().write(true).open(&path);
        let _ = file.and_then(|file| file.set_modified(SystemTime::now()));
    }
}

fn read(path: &Path) -> Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| json::parse(&text).ok())
        .unwrap_or_default()
}

fn token(holder: &Value) -> Option<&str> {
    holder["token"].as_str()
}

/// A lock that cannot be read may still be in the middle of its write, so only its age counts.
fn is_stale(path: &Path) -> bool {
    if age(path).is_some_and(|age| age >= STALE) {
        return true;
    }
    let holder = read(path);
    let Some(pid) = holder["pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
    else {
        return false;
    };
    if pid == std::process::id() {
        // Another holder in this process would still have its turn: an earlier one had this pid.
        return token(&holder).is_none_or(|token| !held_tokens().contains(token));
    }
    liveness(pid, None) == Liveness::Dead
}

fn held_tokens() -> MutexGuard<'static, BTreeSet<String>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}
