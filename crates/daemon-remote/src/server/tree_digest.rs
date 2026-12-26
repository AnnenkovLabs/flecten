//! How many files a move carries and one hash over their paths and bytes. Both ends compute it
//! from the files on disk, so a file that arrived changed or missing shows as a different hash.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::{Result, hash};
use serde::{Deserialize, Serialize};

/// The folders of a profile a migration moves: the Lines state and the lines' personal Atlas pages.
pub(crate) const MIGRATION_ROOTS: [&str; 2] = ["lines", "atlas/lines"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Digest {
    pub files: u64,
    pub sha256: String,
}

fn visit(folder: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            visit(&entry.path(), out)?;
        } else if kind.is_file() {
            out.push(entry.path());
        }
    }
    Ok(())
}

/// The files of the migrated folders below `base`, each with its path written with `/`.
pub(crate) fn migration_files(base: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    for root in MIGRATION_ROOTS {
        let folder = base.join(root);
        if !folder.exists() {
            continue;
        }
        let mut files = Vec::new();
        visit(&folder, &mut files)?;
        for file in files {
            let relative = file.strip_prefix(base).unwrap_or(&file);
            let parts: Vec<_> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect();
            found.push((parts.join("/"), file));
        }
    }
    Ok(found)
}

/// Blocking.
pub(crate) fn tree_digest(base: &Path) -> Result<Digest> {
    let mut rows = Vec::new();
    for (path, file) in migration_files(base)? {
        rows.push(format!("{path}\0{}\n", hash::sha256_hex(&fs::read(file)?)));
    }
    rows.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    Ok(Digest {
        files: rows.len() as u64,
        sha256: hash::sha256_hex(rows.concat().as_bytes()),
    })
}
