//! A user who corrected a store after a failure gets a new plan, as long as no store has moved.

use std::fs;
use std::io::ErrorKind;

use fl_base::fs::sync_directory;
use fl_base::{Error, Result};

use super::files::info;
use super::manifest::{Scope, manifest};
use super::state::{MAX_REVISION, Phase, Source, StoreName, Transaction, layout, save_transaction};

/// Gives the same migration when its stores did not change, and otherwise a new plan with its own
/// folder for backups, so that every earlier copy stays.
pub fn replan_corrected_sources(state: Transaction) -> Result<Transaction> {
    let paths = state.paths();
    if !matches!(
        state.phase,
        Phase::Planned | Phase::BackedUp | Phase::Merged | Phase::Verified
    ) {
        return Ok(state);
    }
    for name in StoreName::ALL {
        if info(&paths.retired(name))?.is_some() {
            return Ok(state);
        }
    }
    let stores = layout(&state.root)?;
    let is_upgrade = state
        .sources
        .iter()
        .any(|source| source.scope == Scope::Full)
        && state.sources.iter().all(|source| stores.has(source.name));
    let mut sources = Vec::new();
    for name in StoreName::ALL.into_iter().filter(|name| stores.has(*name)) {
        let planned = state.sources.iter().find(|source| source.name == name);
        let scope = match planned {
            Some(source) if !is_upgrade => source.scope,
            _ => Scope::Durable,
        };
        let entries = manifest(paths.store(name), scope)?;
        sources.push(Source {
            name,
            scope,
            entries,
        });
    }
    let is_same =
        |(new, old): (&Source, &Source)| new.name == old.name && new.entries == old.entries;
    if !is_upgrade
        && sources.len() == state.sources.len()
        && sources.iter().zip(&state.sources).all(is_same)
    {
        return Ok(state);
    }
    if state.revision >= MAX_REVISION {
        return Err(Error::invalid(format!(
            "Too many storage migration attempts at {}. Review {}.",
            state.root.display(),
            paths.transaction.display()
        )));
    }
    if is_upgrade {
        archive_plan(&state)?;
    }
    let next = Transaction {
        version: 1,
        phase: Phase::Planned,
        alias: stores.alias,
        revision: state.revision + 1,
        sources,
        merged: None,
        root: state.root,
    };
    save_transaction(&next)?;
    Ok(next)
}

/// Keeps the record of a plan that covered the whole store. Saving a record replaces its file, so
/// a second name keeps this one as it is.
fn archive_plan(state: &Transaction) -> Result<()> {
    let paths = state.paths();
    let archive = paths
        .transaction
        .join(format!("state-{}-full.json", state.revision));
    let fail = |error| Error::file("keep", &archive, error);
    match fs::hard_link(&paths.state, &archive) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            if fs::read(&paths.state).map_err(fail)? != fs::read(&archive).map_err(fail)? {
                return Err(Error::invalid(format!(
                    "Preserve the archived migration plan at {} before retrying.",
                    archive.display()
                )));
            }
        }
        Err(error) => return Err(fail(error)),
    }
    sync_directory(&paths.transaction)
}
