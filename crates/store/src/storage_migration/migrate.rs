//! The phases of one migration, from the plan to the published store.

use std::path::{Path, PathBuf};

use fl_base::fs::sync_directory;
use fl_base::{Error, Result};

use super::files::{clear, durable_rename, ensure_directory, info};
use super::lock::assert_no_active_core;
use super::manifest::{Entry, Scope, copy_entries, manifest};
use super::merge::build_merged;
use super::publication::{check_published, retire_sources};
use super::relocation::prepare_relocation;
use super::replan::replan_corrected_sources;
use super::state::{
    Paths, Phase, Source, StoreName, Transaction, alias_current, is_accepted, is_settled, layout,
    read_transaction, save_transaction,
};
use super::{MigrationProgress, MigrationStep};

/// Takes a root through all phases that it has not passed yet. The root is locked.
pub fn migrate_root(
    root: &Path,
    progress: &MigrationProgress,
    backups: &mut Vec<PathBuf>,
) -> Result<()> {
    if is_accepted(root)? {
        if is_settled(root)? {
            return Ok(());
        }
        return Err(Error::invalid(format!(
            "Storage changed after a previous accepted migration at {}. Preserve both stores and review {} before retrying.",
            root.display(),
            Paths::of(root, 0).transaction.display()
        )));
    }
    assert_no_active_core(root)?;
    if prepare_relocation(root)? {
        progress(MigrationStep::Verify, root, backups);
        return Ok(());
    }
    let state = match read_transaction(root)? {
        Some(state) => replan_corrected_sources(state)?,
        None => {
            let state = plan(root)?;
            save_transaction(&state)?;
            state
        }
    };
    let originals = state.paths().originals;
    if !state.sources.is_empty() && !backups.contains(&originals) {
        backups.push(originals);
    }
    let mut migration = Migration {
        paths: state.paths(),
        state,
        is_backup_verified: false,
        is_merge_verified: false,
    };
    progress(MigrationStep::Inspect, root, backups);
    if migration.state.phase == Phase::Ready {
        check_published(&migration.state)?;
        progress(MigrationStep::Publish, root, backups);
        return Ok(());
    }
    while migration.state.phase != Phase::Ready {
        let step = step_of(migration.state.phase);
        if matches!(step, MigrationStep::Backup | MigrationStep::Merge) {
            progress(step, root, backups);
        }
        migration.state.phase = migration.advance()?;
        save_transaction(&migration.state)?;
        progress(step, root, backups);
    }
    Ok(())
}

/// The step that leaves `phase`.
fn step_of(phase: Phase) -> MigrationStep {
    match phase {
        Phase::Planned => MigrationStep::Backup,
        Phase::BackedUp => MigrationStep::Merge,
        Phase::Merged => MigrationStep::Verify,
        _ => MigrationStep::Publish,
    }
}

fn plan(root: &Path) -> Result<Transaction> {
    let (stores, paths) = (layout(root)?, Paths::of(root, 0));
    let mut sources = Vec::new();
    for name in StoreName::ALL.into_iter().filter(|name| stores.has(*name)) {
        sources.push(Source {
            name,
            scope: Scope::Durable,
            entries: manifest(paths.store(name), Scope::Durable)?,
        });
    }
    Ok(Transaction {
        version: 1,
        root: root.to_owned(),
        phase: Phase::Planned,
        alias: stores.alias,
        revision: 0,
        sources,
        merged: None,
    })
}

struct Migration {
    state: Transaction,
    paths: Paths,
    // What this run has proved. An earlier run proves nothing, so a resumed one reads the disk again.
    is_backup_verified: bool,
    is_merge_verified: bool,
}

impl Migration {
    /// Does the work of the present phase and gives the next one.
    fn advance(&mut self) -> Result<Phase> {
        Ok(match self.state.phase {
            Phase::Planned => {
                self.back_up()?;
                Phase::BackedUp
            }
            Phase::BackedUp => {
                self.verify_backups()?;
                self.state.merged = Some(self.build()?);
                self.is_merge_verified = true;
                Phase::Merged
            }
            Phase::Merged => {
                self.verify_backups()?;
                if !self.is_merge_verified && !self.is_merged(&self.paths.staging)? {
                    return Err(self.fault("Staging hash verification failed at", true));
                }
                self.is_merge_verified = true;
                Phase::Verified
            }
            Phase::Verified => Phase::Retiring,
            Phase::Retiring => {
                self.verify_backups()?;
                retire_sources(&self.state)?;
                Phase::Retired
            }
            Phase::Retired => {
                self.publish()?;
                Phase::Published
            }
            Phase::Published | Phase::Ready => {
                alias_current(&self.state.root)?;
                // The rename published a tree that was verified already.
                if !self.is_merge_verified {
                    check_published(&self.state)?;
                }
                Phase::Ready
            }
        })
    }

    fn fault(&self, what: &str, is_staging: bool) -> Error {
        let place = if is_staging {
            &self.paths.staging
        } else {
            &self.paths.current
        };
        let originals = self.paths.originals.display();
        Error::invalid(format!(
            "{what} {}. Originals: {originals}",
            place.display()
        ))
    }

    fn is_merged(&self, folder: &Path) -> Result<bool> {
        match &self.state.merged {
            Some(merged) => Ok(manifest(folder, Scope::Full)? == *merged),
            None => Ok(false),
        }
    }

    fn back_up(&mut self) -> Result<()> {
        let originals = &self.paths.originals;
        ensure_directory(originals)?;
        for source in &self.state.sources {
            let (original, copy) = (
                self.paths.store(source.name),
                originals.join(source.name.as_str()),
            );
            // Only a backup that was never verified is made again.
            clear(&copy)?;
            ensure_directory(&copy)?;
            copy_entries(original, &copy, &source.entries)?;
            if manifest(&copy, source.scope)? != source.entries {
                return Err(Error::invalid(format!(
                    "Storage changed while backing up {}. Close other app versions and retry. Partial backup: {}",
                    original.display(),
                    copy.display()
                )));
            }
        }
        sync_directory(originals)?;
        self.is_backup_verified = true;
        Ok(())
    }

    fn verify_backups(&mut self) -> Result<()> {
        if self.is_backup_verified {
            return Ok(());
        }
        for source in &self.state.sources {
            let copy = self.paths.originals.join(source.name.as_str());
            if manifest(&copy, source.scope)? != source.entries {
                return Err(Error::invalid(format!(
                    "Backup hash verification failed at {}. Original stores were preserved.",
                    copy.display()
                )));
            }
        }
        self.is_backup_verified = true;
        Ok(())
    }

    /// Merges the backups into an empty staging folder.
    fn build(&self) -> Result<Vec<Entry>> {
        clear(&self.paths.staging)?;
        ensure_directory(&self.paths.staging)?;
        build_merged(&self.state)
    }

    fn publish(&mut self) -> Result<()> {
        let (staging, current) = (&self.paths.staging, &self.paths.current);
        let is_staged = info(staging)?.is_some();
        if info(current)?.is_some() {
            if is_staged {
                return Err(self.fault("Cannot publish over", false));
            }
            if !self.is_merge_verified && !self.is_merged(current)? {
                return Err(Error::invalid(format!(
                    "Published storage is unavailable or changed. Originals: {}",
                    self.paths.originals.display()
                )));
            }
        } else {
            // A merge that an interruption left in pieces is made again from the backups.
            if !self.is_merge_verified && !(is_staged && self.is_merged(staging)?) {
                self.verify_backups()?;
                if Some(self.build()?) != self.state.merged {
                    return Err(self.fault("Restored staging failed verification at", true));
                }
            }
            durable_rename(&self.paths.staging, &self.paths.current)?;
        }
        self.is_merge_verified = true;
        Ok(())
    }
}
