//! The records of a migration in `.flecten-migration/v1` and what the root holds now.

use std::collections::HashSet;
use std::io::ErrorKind::{PermissionDenied, Unsupported};
use std::path::{Path, PathBuf};

use fl_base::fs::sync_directory;
use fl_base::paths::{canonical_path, resolve_from};
use fl_base::{Code, Error, Result, codes, time};
use fl_config::link_data_directory;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::files::{durable_write, ensure_directory, info, read_json, read_link};
use super::manifest::{Entry, Scope};

pub const MAX_REVISION: u32 = 1024;
/// The code of the error about a record that cannot be understood.
pub const DAMAGED: Code = Code::new("migration_record_damaged");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Planned,
    BackedUp,
    Merged,
    Verified,
    Retiring,
    Retired,
    Published,
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StoreName {
    Current,
    Legacy,
}

impl StoreName {
    pub const ALL: [StoreName; 2] = [Self::Current, Self::Legacy];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Legacy => "legacy",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub name: StoreName,
    #[serde(default)]
    pub scope: Scope,
    pub entries: Vec<Entry>,
}

/// A started migration. Its file is the proof that the user asked for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transaction {
    pub version: u32,
    pub root: PathBuf,
    pub phase: Phase,
    /// The former name was already a link to the current store.
    pub alias: bool,
    /// Grows when the user corrected the stores and the plan was made again.
    #[serde(default)]
    pub revision: u32,
    pub sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<Vec<Entry>>,
}

impl Transaction {
    pub fn paths(&self) -> Paths {
        Paths::of(&self.root, self.revision)
    }
}

/// The user saw the result of the migration and accepted it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Acceptance {
    pub version: u32,
    pub root: PathBuf,
    pub accepted_at: String,
}

impl Acceptance {
    pub fn is_valid(&self) -> bool {
        self.version == 1 && self.root.is_absolute() && time::is_utc_datetime(&self.accepted_at)
    }
}

/// Where everything of a migration is.
pub struct Paths {
    pub transaction: PathBuf,
    pub current: PathBuf,
    pub legacy: PathBuf,
    pub originals: PathBuf,
    pub staging: PathBuf,
    pub state: PathBuf,
    pub accepted: PathBuf,
    pub lock: PathBuf,
}

impl Paths {
    pub fn of(root: &Path, revision: u32) -> Self {
        let transaction = root.join(".flecten-migration").join("v1");
        let originals = match revision {
            0 => "originals".to_owned(),
            _ => format!("originals-{revision}"),
        };
        Self {
            current: root.join(".flecten"),
            legacy: root.join(".liquid"),
            originals: transaction.join(originals),
            staging: transaction.join("staging"),
            state: transaction.join("state.json"),
            accepted: transaction.join("accepted.json"),
            lock: transaction.join("engine.lock"),
            transaction,
        }
    }

    pub fn store(&self, name: StoreName) -> &Path {
        match name {
            StoreName::Current => &self.current,
            StoreName::Legacy => &self.legacy,
        }
    }

    pub fn retired(&self, name: StoreName) -> PathBuf {
        self.transaction.join(format!("retired-{}", name.as_str()))
    }
}

/// The real paths of the roots without repetitions. A missing root is created.
pub fn normalize_roots(roots: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut seen = HashSet::new();
    let mut real = Vec::new();
    for root in roots {
        if root.as_os_str().is_empty() || root.as_os_str().as_encoded_bytes().contains(&0) {
            return Err(Error::invalid("Invalid storage root"));
        }
        let root = canonical_path(root)?;
        if info(&root)?.is_none() {
            ensure_directory(&root)?;
        }
        if seen.insert(root.clone()) {
            real.push(root);
        }
    }
    Ok(real)
}

/// The stores in a root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub current: bool,
    /// The former folder exists on its own.
    pub legacy: bool,
    /// The former name is a link to the current folder.
    pub alias: bool,
}

impl Layout {
    pub fn has(self, name: StoreName) -> bool {
        match name {
            StoreName::Current => self.current,
            StoreName::Legacy => self.legacy,
        }
    }
}

pub fn layout(root: &Path) -> Result<Layout> {
    let paths = Paths::of(root, 0);
    let (current, legacy) = (paths.current.display(), paths.legacy.display());
    let current_info = info(&paths.current)?;
    if current_info.as_ref().is_some_and(|info| !info.is_dir()) {
        return Err(Error::invalid(format!(
            "Expected a regular storage directory at {current}. Preserve it and resolve its target before retrying."
        )));
    }
    let present = current_info.is_some();
    let Some(info) = info(&paths.legacy)? else {
        return Ok(Layout {
            current: present,
            legacy: false,
            alias: false,
        });
    };
    if info.is_dir() {
        return Ok(Layout {
            current: present,
            legacy: true,
            alias: false,
        });
    }
    if !info.is_symlink() {
        let message = format!("Expected a regular storage directory at {legacy}.");
        return Err(Error::invalid(message));
    }
    let target = resolve_from(root, &read_link(&paths.legacy)?);
    if !same_storage_path(&target, &paths.current)? {
        return Err(Error::invalid(format!(
            "Unsafe legacy alias at {legacy}. It must point to {current}."
        )));
    }
    if !present {
        return Err(Error::invalid(format!(
            "Legacy alias {legacy} has no canonical storage at {current}."
        )));
    }
    Ok(Layout {
        current: true,
        legacy: false,
        alias: true,
    })
}

pub fn same_storage_path(left: &Path, right: &Path) -> Result<bool> {
    Ok(canonical_path(left)? == canonical_path(right)?)
}

/// A record of the migration. One that cannot be understood is an error, so nothing replaces it.
pub fn read_record<T: DeserializeOwned>(
    path: &Path,
    is_valid: &dyn Fn(&T) -> bool,
) -> Result<Option<T>> {
    let damaged = || {
        let text = format!(
            "The migration record {} is damaged. Restore it from a backup, or keep a copy of the folder and ask for help.",
            path.display()
        );
        Error::new(DAMAGED, text)
    };
    let value = match read_json(path) {
        Ok(Some(value)) => value,
        Ok(None) => return Ok(None),
        Err(error) if error.code == codes::INVALID_JSON => return Err(damaged()),
        Err(error) => return Err(error),
    };
    let record = fl_base::json::from_value(value).ok().filter(is_valid);
    record.map(Some).ok_or_else(damaged)
}

/// The started migration of a root. A store that was accepted elsewhere and moved here has none:
/// it needs a check of its own.
pub fn read_transaction(root: &Path) -> Result<Option<Transaction>> {
    if relocation_source(root)?.is_some() {
        return Ok(None);
    }
    let is_valid = |state: &Transaction| {
        let mut entries = state.sources.iter().flat_map(|source| &source.entries);
        state.version == 1
            && state.revision <= MAX_REVISION
            && entries.all(Entry::is_valid)
            && state.merged.iter().flatten().all(Entry::is_valid)
    };
    let state = read_record::<Transaction>(&Paths::of(root, 0).state, &is_valid)?;
    if let Some(state) = &state
        && !same_storage_path(&state.root, root)?
    {
        let other = state.root.display();
        return Err(Error::invalid(format!(
            "Migration belongs to a different root: {other}. Open the project there once to finish it."
        )));
    }
    Ok(state)
}

pub fn save_transaction(state: &Transaction) -> Result<()> {
    let text = serde_json::to_string(state)? + "\n";
    durable_write(&state.paths().state, &text)
}

pub fn read_acceptance(root: &Path) -> Result<Option<Acceptance>> {
    read_record(&Paths::of(root, 0).accepted, &Acceptance::is_valid)
}

pub fn is_accepted(root: &Path) -> Result<bool> {
    let acceptance = read_acceptance(root)?;
    acceptance.map_or(Ok(false), |acceptance| {
        same_storage_path(&acceptance.root, root)
    })
}

/// Where the store of this root was accepted, when that was at another place.
pub fn relocation_source(root: &Path) -> Result<Option<PathBuf>> {
    let Some(acceptance) = read_acceptance(root)? else {
        return Ok(None);
    };
    let moved = !same_storage_path(&acceptance.root, root)?;
    Ok(moved.then_some(acceptance.root))
}

pub fn mark_accepted(root: &Path) -> Result<()> {
    let acceptance = Acceptance {
        version: 1,
        root: root.to_owned(),
        accepted_at: time::now_iso(),
    };
    let text = serde_json::to_string(&acceptance)? + "\n";
    durable_write(&Paths::of(root, 0).accepted, &text)
}

/// Whether nothing is left to migrate. A former name that is missing is linked again.
pub fn is_settled(root: &Path) -> Result<bool> {
    let stores = layout(root)?;
    if !stores.current || stores.legacy {
        return Ok(false);
    }
    if !stores.alias {
        alias_current(root)?;
    }
    Ok(true)
}

/// Makes the former name of the store a link to the current one. A disk without links, such as a
/// network share seen from Windows, goes without: only old paths and old versions use that name.
pub fn alias_current(root: &Path) -> Result<()> {
    let paths = Paths::of(root, 0);
    if info(&paths.legacy)?.is_some() {
        if layout(root)?.alias {
            return Ok(());
        }
        let legacy = paths.legacy.display();
        return Err(Error::invalid(format!(
            "Cannot replace independent storage at {legacy}"
        )));
    }
    match link_data_directory(&paths.current, &paths.legacy) {
        Ok(()) => sync_directory(root),
        Err(error) if matches!(error.kind(), Unsupported | PermissionDenied) => Ok(()),
        Err(error) => Err(Error::file("link", &paths.legacy, error)),
    }
}
