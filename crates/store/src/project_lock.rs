//! One core per project: only its holder writes the sessions, the queue and the checkpoints.

use std::path::Path;
use std::time::Duration;

use fl_base::fs::{LockHolder, ProcessLock, read_process_lock};
use fl_base::paths::project_paths;
use fl_base::{BoxFuture, Result};
use fl_config::migrate_data_directory;

/// How long a live holder usually gets to let go: a project that is opened again restarts its core.
pub const LOCK_WAIT: Duration = Duration::from_secs(5);

/// Makes this core the only one of the project. A dead holder loses the lock at once, and a
/// read-only project runs without one.
pub fn lock_project(root: &Path, wait: Duration) -> BoxFuture<'static, Result<ProcessLock>> {
    let migrated = migrate_data_directory(root);
    let path = project_paths(root).lock;
    Box::pin(async move {
        migrated?;
        ProcessLock::acquire(&path, wait).await
    })
}

/// The other process that works in the project, if one does.
pub fn read_project_lock(root: &Path) -> Option<LockHolder> {
    read_process_lock(&project_paths(root).lock)
}
