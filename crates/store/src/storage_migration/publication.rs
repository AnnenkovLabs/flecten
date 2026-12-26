//! Takes the old stores out of the way and checks the new one.

use std::fs;

use fl_base::fs::sync_directory;
use fl_base::{Error, Result};

use super::files::{clear, durable_rename, ensure_directory, info};
use super::lock::assert_no_active_core;
use super::manifest::{Scope, copy_entries, manifest};
use super::state::{Transaction, is_settled};

/// Fails unless the published store is exactly the merged one and no former store is left.
pub fn check_published(state: &Transaction) -> Result<()> {
    let paths = state.paths();
    let merged = state.merged.as_ref();
    let is_whole = match merged {
        Some(merged) => manifest(&paths.current, Scope::Full)? == *merged,
        None => false,
    };
    if !is_whole {
        return Err(Error::invalid(format!(
            "Published storage failed hash verification at {}. Originals remain in {}.",
            paths.current.display(),
            paths.originals.display()
        )));
    }
    if is_settled(&state.root)? {
        return Ok(());
    }
    Err(Error::invalid(format!(
        "Cannot replace independent storage at {}",
        paths.legacy.display()
    )))
}

/// Renames the old stores into the folder of the migration, each only while it still matches its
/// backup.
pub fn retire_sources(state: &Transaction) -> Result<()> {
    let paths = state.paths();
    let originals = paths.originals.display();
    assert_no_active_core(&state.root)?;
    for source in &state.sources {
        let original = paths.store(source.name);
        let retired = paths.retired(source.name);
        let is_present = info(original)?.is_some();
        if info(&retired)?.is_some() {
            if is_present {
                return Err(Error::invalid(format!(
                    "Storage changed during migration at {}. Originals: {originals}",
                    original.display()
                )));
            }
            if manifest(&retired, source.scope)? == source.entries {
                continue;
            }
            if source.scope == Scope::Durable {
                return Err(Error::invalid(format!(
                    "Retired storage changed at {}. Preserve its rebuildable originals and review {originals} before retrying.",
                    retired.display()
                )));
            }
            clear(&retired)?;
        }
        if !is_present {
            // The target of a lost rename is made again from the verified backup.
            ensure_directory(&retired)?;
            let backup = paths.originals.join(source.name.as_str());
            copy_entries(&backup, &retired, &source.entries)?;
            if manifest(&retired, source.scope)? != source.entries {
                return Err(Error::invalid(format!(
                    "Retired storage verification failed at {}",
                    retired.display()
                )));
            }
            continue;
        }
        if manifest(original, source.scope)? != source.entries {
            return Err(Error::invalid(format!(
                "Storage changed since backup at {}. Close other app versions. Originals: {originals}",
                original.display()
            )));
        }
        durable_rename(original, &retired)?;
    }
    // The link has no target now, so it is looked at without following it.
    if state.alias
        && let Some(link) = info(&paths.legacy)?
    {
        if !link.is_symlink() {
            return Err(Error::invalid(format!(
                "Storage alias changed at {}. Originals: {originals}",
                paths.legacy.display()
            )));
        }
        remove_link(&paths.legacy).map_err(|error| Error::file("remove", &paths.legacy, error))?;
        sync_directory(&state.root)?;
    }
    Ok(())
}

/// On Windows the former name is a junction, which is removed as a folder.
fn remove_link(path: &std::path::Path) -> std::io::Result<()> {
    if cfg!(windows) {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}
