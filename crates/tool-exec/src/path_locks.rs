//! Lets calls that change different files run at the same time.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use fl_base::paths::canonical_or_resolved;
use fl_base::{Abort, BoxFuture, Error, abortable};
use fl_text::{PatchOp, parse_apply_patch};
use serde_json::Value;
use tokio::sync::Notify;

use crate::paths::{absolute, text};

/// The files a call of a file tool changes; `None` for a call that can change anything.
pub fn mutation_paths(tool: &str, args: &Value) -> Option<Vec<String>> {
    match tool {
        "edit" | "write" | "notebook_edit" => {
            let path = args.get("path")?.as_str()?;
            (!path.trim().is_empty()).then(|| vec![path.to_owned()])
        }
        // Pictures are created only under a free name, so they can be made side by side.
        "generate_image" => Some(Vec::new()),
        "apply_patch" => patch_paths(args.get("patch")?.as_str()?).ok(),
        _ => None,
    }
}

/// Every path a patch names, the new places of moved files included.
pub(crate) fn patch_paths(patch: &str) -> Result<Vec<String>, String> {
    let mut paths = Vec::new();
    for file in parse_apply_patch(patch)? {
        paths.push(file.path);
        if let PatchOp::Update {
            move_to: Some(target),
            ..
        } = file.op
        {
            paths.push(target);
        }
    }
    Ok(paths)
}

/// A call that changes files or waits to. It leaves the queue when it ends.
struct Place {
    ticket: u64,
    /// `None` is everything.
    paths: Option<BTreeSet<String>>,
}

impl Place {
    fn conflicts(&self, other: &Place) -> bool {
        match (&self.paths, &other.paths) {
            (Some(mine), Some(others)) => !mine.is_disjoint(others),
            _ => true,
        }
    }
}

#[derive(Default)]
struct Queue {
    places: Vec<Place>,
    next: u64,
}

impl Queue {
    fn is_first(&self, ticket: u64) -> bool {
        let Some(at) = self.places.iter().position(|place| place.ticket == ticket) else {
            return true;
        };
        let (before, mine) = (&self.places[..at], &self.places[at]);
        !before.iter().any(|place| place.conflicts(mine))
    }
}

/// Locks by path, given out in the order they were asked for: a call waits only for the calls
/// before it that change the same files, so a test runs after the edits it was sent with.
#[derive(Default)]
pub struct PathMutexPool {
    queue: Mutex<Queue>,
    released: Notify,
}

/// What a call may change until this is dropped. Dropped before its turn, it gives the turn up.
pub struct PathLock<'a> {
    pool: &'a PathMutexPool,
    ticket: u64,
}

impl Drop for PathLock<'_> {
    fn drop(&mut self) {
        let mut queue = self.pool.queue();
        queue.places.retain(|place| place.ticket != self.ticket);
        drop(queue);
        self.pool.released.notify_waiters();
    }
}

impl PathMutexPool {
    /// Waits until the call may change its files. Fails with the reason when the signal fires.
    pub fn acquire<'a>(
        &'a self,
        tool: &str,
        args: &Value,
        cwd: &Path,
        signal: &Abort,
    ) -> BoxFuture<'a, Result<PathLock<'a>, Error>> {
        let paths = mutation_paths(tool, args)
            .map(|paths| paths.iter().map(|path| key(cwd, path)).collect());
        let lock = self.queue_up(paths);
        let wait = async move {
            loop {
                let released = self.released.notified();
                tokio::pin!(released);
                // Listens before it looks, so a release in between is not missed.
                released.as_mut().enable();
                if self.queue().is_first(lock.ticket) {
                    return Ok(lock);
                }
                released.await;
            }
        };
        abortable(Box::pin(wait), signal)
    }

    fn queue_up(&self, paths: Option<BTreeSet<String>>) -> PathLock<'_> {
        let mut queue = self.queue();
        let ticket = queue.next;
        queue.next += 1;
        queue.places.push(Place { ticket, paths });
        PathLock { pool: self, ticket }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The files that any chat of this process changes now.
static FILES: LazyLock<PathMutexPool> = LazyLock::new(PathMutexPool::default);

/// Keeps every other chat from the files that a call names until this is dropped. A call that can
/// change anything, such as a command, waits for nobody here: it can run for hours.
pub(crate) async fn lock_files(
    tool: &str,
    args: &Value,
    cwd: &Path,
    signal: &Abort,
) -> Result<Option<PathLock<'static>>, Error> {
    if mutation_paths(tool, args).is_none() {
        return Ok(None);
    }
    FILES.acquire(tool, args, cwd, signal).await.map(Some)
}

/// One name for all spellings of a file: links and `~` resolved, on Windows without case.
fn key(cwd: &Path, path: &str) -> String {
    let real = text(&canonical_or_resolved(&absolute(cwd, path)));
    if cfg!(windows) {
        return real.replace('\\', "/").to_lowercase();
    }
    real
}
