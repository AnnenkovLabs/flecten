//! A record that cannot be read any more, for example after a power cut, holds the project closed.
//! It is set aside together with what the cut off migration made, never deleted, and only where the
//! folders themselves say that no chats can get lost.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::{Error, Result};

use super::files::{durable_rename, ensure_directory, info};
use super::lock::{RootLock, assert_no_active_core};
use super::state::{
    DAMAGED, Paths, StoreName, is_settled, layout, mark_accepted, read_acceptance, read_transaction,
};

/// A record that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamagedRecord {
    pub path: PathBuf,
    /// False when the chats may be in the middle of the move: only a person can look at them.
    pub can_repair: bool,
}

enum Way {
    /// The stores still stand where they were: the migration is planned again.
    PlanAgain,
    /// The store was moved and verified before the damage: only the mark is written again.
    Accept,
}

pub fn damaged_record(root: &Path) -> Result<Option<DamagedRecord>> {
    let Some(path) = find(root)? else {
        return Ok(None);
    };
    let can_repair = way(root, &path)?.is_some();
    Ok(Some(DamagedRecord { path, can_repair }))
}

pub fn repair_record(root: &Path) -> Result<()> {
    let _lock = RootLock::take(root)?;
    let Some(path) = find(root)? else {
        return Ok(());
    };
    assert_no_active_core(root)?;
    let paths = Paths::of(root, 0);
    let Some(way) = way(root, &path)? else {
        return Err(Error::invalid(format!(
            "The chats at {} may be in the middle of the move. Keep a copy of the folder and ask for help.",
            root.display()
        )));
    };
    let aside = free_folder(&paths.transaction)?;
    ensure_directory(&aside)?;
    if matches!(way, Way::PlanAgain) {
        // A new plan starts with an empty folder for backups, so the earlier ones go along.
        for name in made(&paths.transaction)? {
            durable_rename(&paths.transaction.join(&name), &aside.join(&name))?;
        }
    }
    // The record goes last: until then a repair that was cut off is asked for again.
    if let Some(name) = path.file_name() {
        durable_rename(&path, &aside.join(name))?;
    }
    if matches!(way, Way::Accept) && is_settled(root)? {
        mark_accepted(root)?;
    }
    Ok(())
}

fn find(root: &Path) -> Result<Option<PathBuf>> {
    let paths = Paths::of(root, 0);
    match read_acceptance(root) {
        Err(error) if error.code == DAMAGED => return Ok(Some(paths.accepted)),
        Ok(None) => {}
        accepted => return accepted.map(|_| None),
    }
    match read_transaction(root) {
        Err(error) if error.code == DAMAGED => Ok(Some(paths.state)),
        state => state.map(|_| None),
    }
}

fn way(root: &Path, record: &Path) -> Result<Option<Way>> {
    let paths = Paths::of(root, 0);
    // A layout that is not safe to use is not touched.
    let Ok(stores) = layout(root) else {
        return Ok(None);
    };
    let is_single = stores.current && !stores.legacy;
    if !stores.current && !stores.legacy {
        let is_empty = made(&paths.transaction)?.is_empty() && !has_retired(&paths)?;
        return Ok(is_empty.then_some(Way::PlanAgain));
    }
    if record == paths.accepted {
        return Ok(is_single.then_some(Way::Accept));
    }
    if !has_retired(&paths)? {
        return Ok(Some(Way::PlanAgain));
    }
    // The merged store takes its place in one rename, and `staging` is gone from then on.
    let is_published = is_single && info(&paths.staging)?.is_none();
    Ok(is_published.then_some(Way::Accept))
}

fn has_retired(paths: &Paths) -> Result<bool> {
    for name in StoreName::ALL {
        if info(&paths.retired(name))?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The names of the copies that a migration made: `staging`, `originals` and its later revisions.
fn made(transaction: &Path) -> Result<Vec<String>> {
    let fail = |error| Error::file("read", transaction, error);
    if info(transaction)?.is_none() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(transaction).map_err(fail)? {
        let name = entry.map_err(fail)?.file_name();
        let name = name.to_string_lossy();
        if name == "staging" || name == "originals" || name.starts_with("originals-") {
            names.push(name.into_owned());
        }
    }
    Ok(names)
}

fn free_folder(transaction: &Path) -> Result<PathBuf> {
    let mut number = 1;
    loop {
        let folder = transaction.join(format!("damaged-{number}"));
        if info(&folder)?.is_none() {
            return Ok(folder);
        }
        number += 1;
    }
}
