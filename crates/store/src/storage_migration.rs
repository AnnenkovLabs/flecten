//! Joins the present store `.flecten` and the former one `.liquid` of a folder into one. The stores
//! are copied and verified before anything is replaced, every step is on the disk before the next
//! one starts, and nothing counts as done until the user accepts the result.

mod files;
mod lock;
mod manifest;
mod merge;
mod migrate;
mod publication;
mod relocation;
mod repair;
mod replan;
mod state;

use std::path::{Path, PathBuf};

use fl_base::{BoxFuture, Error, Result, task};
pub use fl_proto::storage_migration::MigrationStep;

use files::ensure_directory;
use lock::{RootLock, assert_no_active_core};
use migrate::migrate_root;
use publication::check_published;
use relocation::{interrupted_relocation, verify_relocation};
pub use repair::DamagedRecord;
use state::{
    Paths, Phase, alias_current, is_accepted, is_settled, layout, mark_accepted, normalize_roots,
    read_transaction,
};

/// Hears of every step: the root it happens in and the folders with the saved copies so far.
pub type MigrationProgress = dyn Fn(MigrationStep, &Path, &[PathBuf]) + Send + Sync;

fn with_roots<T: Send + 'static>(
    name: &'static str,
    roots: &[PathBuf],
    work: impl FnOnce(&[PathBuf]) -> Result<T> + Send + 'static,
) -> BoxFuture<'static, Result<T>> {
    let roots = roots.to_owned();
    task::blocking(name, Box::new(move || work(&normalize_roots(&roots)?)))
}

/// Whether the user already started a migration that did not get to its end. Its record is the
/// proof, so it may go on without a question.
pub fn interrupted_storage_migration(roots: &[PathBuf]) -> BoxFuture<'static, Result<bool>> {
    with_roots("storage migration lookup", roots, |roots| {
        for root in roots {
            if !is_accepted(root)?
                && (read_transaction(root)?.is_some() || interrupted_relocation(root)?)
            {
                return Ok(true);
            }
        }
        Ok(false)
    })
}

/// Whether one of the roots needs a migration. No store is opened, and only a root that has never
/// held data gets an empty store at once.
pub fn inspect_storage_migration(roots: &[PathBuf]) -> BoxFuture<'static, Result<bool>> {
    with_roots("storage inspection", roots, |roots| {
        let mut is_required = false;
        for root in roots {
            is_required |= needs_migration(root)?;
        }
        Ok(is_required)
    })
}

fn needs_migration(root: &Path) -> Result<bool> {
    if is_accepted(root)? {
        return Ok(!is_settled(root)?);
    }
    let _lock = RootLock::take(root)?;
    let transaction = read_transaction(root)?;
    // A layout that is not safe to use is explained when the migration starts.
    let Ok(stores) = layout(root) else {
        return Ok(true);
    };
    if is_accepted(root)? {
        return Ok(!is_settled(root)?);
    }
    if transaction.is_some() || stores.current || stores.legacy {
        return Ok(true);
    }
    ensure_directory(&Paths::of(root, 0).current)?;
    alias_current(root)?;
    mark_accepted(root)?;
    Ok(false)
}

/// Migrates all roots, or continues where an earlier run stopped. The result still waits for
/// `accept_storage_migration`.
pub fn migrate_storage_roots(
    roots: &[PathBuf],
    progress: Box<MigrationProgress>,
) -> BoxFuture<'static, Result<()>> {
    with_roots("storage migration", roots, move |roots| {
        let mut backups = Vec::new();
        for root in roots {
            if is_accepted(root)? && is_settled(root)? {
                continue;
            }
            let _lock = RootLock::take(root)?;
            migrate_root(root, &*progress, &mut backups)?;
        }
        Ok(())
    })
}

/// The first record of the roots that cannot be read any more.
pub fn damaged_storage_record(
    roots: &[PathBuf],
) -> BoxFuture<'static, Result<Option<DamagedRecord>>> {
    with_roots("storage record lookup", roots, |roots| {
        for root in roots {
            if let Some(found) = repair::damaged_record(root)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    })
}

/// Sets the damaged records of the roots aside, where that cannot lose a chat.
pub fn repair_storage_records(roots: &[PathBuf]) -> BoxFuture<'static, Result<()>> {
    with_roots("storage record repair", roots, |roots| {
        roots
            .iter()
            .try_for_each(|root| repair::repair_record(root))
    })
}

/// Marks the migrated stores as accepted, all of them or none.
pub fn accept_storage_migration(roots: &[PathBuf]) -> BoxFuture<'static, Result<()>> {
    with_roots("storage acceptance", roots, |roots| {
        // Every pending root stays locked from its check to the last mark.
        let mut verified = Vec::new();
        for root in roots {
            if is_accepted_whole(root)? {
                continue;
            }
            let lock = RootLock::take(root)?;
            if is_accepted_whole(root)? {
                continue;
            }
            assert_no_active_core(root)?;
            if !verify_relocation(root)? {
                let state = read_transaction(root)?.filter(|state| state.phase == Phase::Ready);
                let unfinished = || {
                    format!(
                        "Migration must finish before acceptance: {}",
                        root.display()
                    )
                };
                check_published(&state.ok_or_else(|| Error::invalid(unfinished()))?)?;
            }
            verified.push((root, lock));
        }
        verified
            .iter()
            .try_for_each(|(root, _)| assert_no_active_core(root))?;
        verified
            .iter()
            .try_for_each(|(root, _)| mark_accepted(root))
    })
}

fn is_accepted_whole(root: &Path) -> Result<bool> {
    if !is_accepted(root)? {
        return Ok(false);
    }
    if is_settled(root)? {
        return Ok(true);
    }
    Err(Error::invalid(format!(
        "Accepted storage changed at {}. Review {}.",
        root.display(),
        Paths::of(root, 0).transaction.display()
    )))
}
