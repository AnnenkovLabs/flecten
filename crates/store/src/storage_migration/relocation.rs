//! An accepted store whose folder moved to another place. It is never accepted there on its own,
//! even when its data did not change.

use std::path::{Path, PathBuf};

use fl_base::paths::resolve_from;
use fl_base::{Error, Result, hash};
use serde::{Deserialize, Serialize};

use super::files::{durable_rename, durable_write, info, read_link};
use super::lock::assert_no_active_core;
use super::manifest::{Entry, Scope, manifest};
use super::state::{
    Acceptance, Paths, alias_current, is_settled, read_acceptance, read_record, relocation_source,
    same_storage_path,
};

/// What the store held when it was found at its new place.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Proof {
    version: u32,
    root: PathBuf,
    previous_acceptance: Acceptance,
    entries: Vec<Entry>,
}

impl Proof {
    fn is_valid(&self) -> bool {
        self.version == 1
            && self.previous_acceptance.is_valid()
            && self.entries.iter().all(Entry::is_valid)
    }
}

/// The files for one pair of places: the proof and the former link.
fn relocation_paths(root: &Path, source: &Path) -> (PathBuf, PathBuf) {
    let pair = serde_json::json!([source.to_string_lossy(), root.to_string_lossy()]);
    let key = hash::sha256_hex(pair.to_string().as_bytes());
    let folder = Paths::of(root, 0).transaction;
    (
        folder.join(format!("relocation-{key}.json")),
        folder.join(format!("relocation-{key}-legacy")),
    )
}

fn read_proof(root: &Path, source: &Path) -> Result<Option<Proof>> {
    let (path, _) = relocation_paths(root, source);
    let Some(proof) = read_record(&path, &Proof::is_valid)? else {
        return Ok(None);
    };
    if proof.root == root && read_acceptance(root)?.as_ref() == Some(&proof.previous_acceptance) {
        return Ok(Some(proof));
    }
    let message = "Relocation verification belongs to a different storage location";
    Err(Error::invalid(message))
}

/// Replaces only the exact former link; any other target is left alone and refused.
fn relocate_alias(root: &Path, source: &Path) -> Result<()> {
    let paths = Paths::of(root, 0);
    let (current, legacy) = (paths.current.display(), paths.legacy.display());
    if !info(&paths.current)?.is_some_and(|info| info.is_dir()) {
        return Err(Error::invalid(format!(
            "Relocated storage must remain a regular directory at {current}"
        )));
    }
    let Some(link) = info(&paths.legacy)? else {
        return alias_current(root);
    };
    if !link.is_symlink() {
        return Err(Error::invalid(format!(
            "Independent legacy storage remains at {legacy}. Preserve both stores."
        )));
    }
    let target = resolve_from(root, &read_link(&paths.legacy)?);
    if same_storage_path(&target, &paths.current)? {
        return Ok(());
    }
    if !same_storage_path(&target, &Paths::of(source, 0).current)? {
        return Err(Error::invalid(format!(
            "Unsafe legacy alias at {legacy}. It does not match the accepted storage."
        )));
    }
    let (_, archived) = relocation_paths(root, source);
    if info(&archived)?.is_some() {
        return Err(Error::invalid(format!(
            "Preserve the previous compatibility alias at {} before retrying.",
            archived.display()
        )));
    }
    durable_rename(&paths.legacy, &archived)?;
    alias_current(root)
}

fn changed(root: &Path) -> Error {
    Error::invalid(format!(
        "Relocated storage changed after verification at {}. Preserve it.",
        root.display()
    ))
}

/// Records what a moved store holds, so that the user can accept it. False for a store that was
/// not accepted elsewhere.
pub fn prepare_relocation(root: &Path) -> Result<bool> {
    let Some(source) = relocation_source(root)? else {
        return Ok(false);
    };
    assert_no_active_core(root)?;
    relocate_alias(root, &source)?;
    let entries = manifest(&Paths::of(root, 0).current, Scope::Durable)?;
    if let Some(proof) = read_proof(root, &source)? {
        return if proof.entries == entries {
            Ok(true)
        } else {
            Err(changed(root))
        };
    }
    if let Some(previous_acceptance) = read_acceptance(root)? {
        let root = root.to_owned();
        let (path, _) = relocation_paths(&root, &source);
        let proof = Proof {
            version: 1,
            root,
            previous_acceptance,
            entries,
        };
        durable_write(&path, &(serde_json::to_string(&proof)? + "\n"))?;
    }
    Ok(true)
}

/// Whether the check of a moved store was made and still waits for the user.
pub fn interrupted_relocation(root: &Path) -> Result<bool> {
    match relocation_source(root)? {
        Some(source) => Ok(read_proof(root, &source)?.is_some()),
        None => Ok(false),
    }
}

/// Compares a moved store with its proof once more before it is accepted. False for a store that
/// was not accepted elsewhere.
pub fn verify_relocation(root: &Path) -> Result<bool> {
    let Some(source) = relocation_source(root)? else {
        return Ok(false);
    };
    let place = root.display();
    let unverified =
        || format!("Verify relocated storage before accepting its new location: {place}");
    let proof = read_proof(root, &source)?.ok_or_else(|| Error::invalid(unverified()))?;
    if !is_settled(root)? {
        return Err(Error::invalid(format!(
            "Relocated storage layout changed at {place}. Preserve both stores."
        )));
    }
    if manifest(&Paths::of(root, 0).current, Scope::Durable)? != proof.entries {
        return Err(changed(root));
    }
    Ok(true)
}
