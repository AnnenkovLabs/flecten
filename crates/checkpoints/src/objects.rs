//! Content-addressed blobs of checkpoints: `objects/<sha256>`, written once.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use fl_base::fs::write_atomic_sync;
use fl_base::hash::sha256_hex;
use fl_base::{Abort, Error, Result};
use fl_ports::CheckpointFile;
use fl_ports::codes::checkpoint as codes;

use crate::paths::lstat_or_none;

const OBJECT_MODE: u32 = 0o600;

pub(crate) fn is_hash(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The objects that the files refer to, each once.
pub(crate) fn hashes_of(files: &[CheckpointFile]) -> HashSet<&str> {
    files
        .iter()
        .flat_map(|file| [&file.before_hash, &file.after_hash])
        .filter_map(|hash| hash.as_deref())
        .collect()
}

fn missing(hash: &str) -> Error {
    Error::new(
        codes::OBJECT_MISSING,
        format!("Checkpoint object is missing: {hash}"),
    )
}

/// The object folder of a checkpoint store.
pub struct ObjectStore {
    dir: PathBuf,
}

impl ObjectStore {
    /// Objects below `dir`.
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The folder of the objects.
    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// The content behind a hash.
    pub fn read(&self, hash: &str) -> Result<Vec<u8>> {
        let path = self.dir.join(hash);
        fs::read(&path).map_err(|error| match error.kind() {
            ErrorKind::NotFound => missing(hash),
            _ => Error::file("read", &path, error),
        })
    }

    /// The bytes of one object; none when it is gone.
    pub(crate) fn size(&self, hash: &str) -> u64 {
        fs::metadata(self.dir.join(hash)).map_or(0, |info| info.len())
    }

    /// Keeps `content` and gives its hash. Blocks.
    pub fn store(&self, content: &[u8], signal: &Abort) -> Result<String> {
        signal.check()?;
        let hash = sha256_hex(content);
        let path = self.dir.join(&hash);
        if !lstat_or_none(&path)?.is_some_and(|info| info.is_file()) {
            write_atomic_sync(&path, content, Some(OBJECT_MODE))?;
        }
        signal.check()?;
        Ok(hash)
    }

    /// The bytes of the distinct objects of `files`; `known` saves looking at them again.
    pub(crate) fn sum_bytes(
        &self,
        files: &[CheckpointFile],
        known: &HashMap<String, u64>,
    ) -> Result<u64> {
        let mut total = 0;
        for hash in hashes_of(files) {
            total += match known.get(hash) {
                Some(size) => *size,
                None => {
                    let path = self.dir.join(hash);
                    fs::metadata(&path)
                        .map_err(|error| match error.kind() {
                            ErrorKind::NotFound => missing(hash),
                            _ => Error::file("read", &path, error),
                        })?
                        .len()
                }
            };
        }
        Ok(total)
    }

    /// Removes every object that is not in `referenced`; gives how many and how many bytes.
    pub(crate) fn sweep(&self, referenced: &HashSet<&str>, signal: &Abort) -> Result<(u64, u64)> {
        let (mut removed, mut freed) = (0, 0);
        for (name, path) in files_in(&self.dir)? {
            signal.check()?;
            if !is_hash(&name) || referenced.contains(name.as_str()) {
                continue;
            }
            let Some(info) = lstat_or_none(&path)? else {
                continue;
            };
            remove_if_there(&path)?;
            removed += 1;
            freed += info.len();
        }
        Ok((removed, freed))
    }
}

/// The regular files of a folder; none when it does not exist.
pub(crate) fn files_in(dir: &std::path::Path) -> Result<Vec<(String, PathBuf)>> {
    let failed = |error| Error::file("list", dir, error);
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(failed(error)),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(failed)?;
        if entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            files.push((name, entry.path()));
        }
    }
    Ok(files)
}

pub(crate) fn remove_if_there(path: &std::path::Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(Error::file("remove", path, error))
        }
        _ => Ok(()),
    }
}
