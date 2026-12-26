//! What a store contains, with the digest of every file, and copies that match it.

use std::cmp::Ordering;
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use fl_base::fs::{open_regular, sync_directory};
use fl_base::{Error, Result, hash};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::files::{ensure_directory, info, mode_of, read_link, set_mode, symlink};
use crate::concurrent::map_concurrent;

const CHUNK: usize = 1024 * 1024;

/// How much of a store a plan covers. Plans of the first version cover all of it; now everything
/// that can be made again moves with its folder and is not hashed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    #[default]
    Full,
    Durable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Relative to the store, with `/` on every system.
    pub path: String,
    #[serde(flatten)]
    pub content: Content,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Content {
    Directory { mode: u32 },
    File { mode: u32, hash: String, size: u64 },
    Symlink { target: String },
}

impl Entry {
    pub fn is_directory(&self) -> bool {
        matches!(self.content, Content::Directory { .. })
    }

    /// A saved entry never leads out of its store.
    pub fn is_valid(&self) -> bool {
        let hashed = match &self.content {
            Content::File { hash, .. } => hash.len() == 64,
            _ => true,
        };
        hashed && is_inner_path(&self.path)
    }
}

fn is_inner_path(path: &str) -> bool {
    let plain = |part: &str| !matches!(part, "" | "." | "..") && !part.contains(['\\', '\0']);
    path.split('/').all(plain) && !Path::new(path).is_absolute()
}

/// Caches and logs that Flecten makes again.
pub fn is_rebuildable(path: &str) -> bool {
    let top = path.split('/').next().unwrap_or_default();
    matches!(top, "cache" | "diagnostics" | "shadow") || path == "sidecar.lock"
}

/// The order of paths in saved manifests, by UTF-16 units.
pub fn compare_paths(left: &str, right: &str) -> Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

/// Everything below `root` in a fixed order, each directory before what is in it.
pub fn manifest(root: &Path, scope: Scope) -> Result<Vec<Entry>> {
    if !info(root)?.is_some_and(|info| info.is_dir()) {
        let message = format!("Unsafe storage directory: {}", root.display());
        return Err(Error::invalid(message));
    }
    let mut entries = Vec::new();
    list(root, "", scope, &mut entries)?;
    let files: Vec<usize> = (0..entries.len())
        .filter(|index| matches!(entries[*index].content, Content::File { .. }))
        .collect();
    let digests = map_concurrent(&files, &|index| {
        digest_file(&root.join(&entries[*index].path))
    })?;
    for (index, (digest, length)) in files.into_iter().zip(digests) {
        if let Content::File { hash, size, .. } = &mut entries[index].content {
            (*hash, *size) = (digest, length);
        }
    }
    Ok(entries)
}

fn list(directory: &Path, prefix: &str, scope: Scope, entries: &mut Vec<Entry>) -> Result<()> {
    let fail = |error| Error::file("read", directory, error);
    let mut children = Vec::new();
    for child in fs::read_dir(directory).map_err(fail)? {
        let child = child.map_err(fail)?;
        let absolute = child.path();
        let name = child.file_name().into_string().ok();
        let path = name.map(|name| match prefix {
            "" => name,
            _ => format!("{prefix}/{name}"),
        });
        let path = path
            .filter(|path| is_inner_path(path))
            .ok_or_else(|| unsupported(&absolute))?;
        if scope == Scope::Full || !is_rebuildable(&path) {
            let info = child
                .metadata()
                .map_err(|error| Error::file("read", &absolute, error))?;
            children.push((path, absolute, info));
        }
    }
    children.sort_by(|left, right| compare_paths(&left.0, &right.0));
    for (path, absolute, info) in children {
        let content = content_of(&absolute, &info)?;
        let entry = Entry { path, content };
        if entry.is_directory() {
            let inner = entry.path.clone();
            entries.push(entry);
            list(&absolute, &inner, scope, entries)?;
        } else {
            entries.push(entry);
        }
    }
    Ok(())
}

fn content_of(path: &Path, info: &Metadata) -> Result<Content> {
    let mode = mode_of(info);
    if info.is_symlink() {
        let target = read_link(path)?.into_os_string().into_string();
        return Ok(Content::Symlink {
            target: target.map_err(|_| unsupported(path))?,
        });
    }
    if info.is_dir() {
        return Ok(Content::Directory { mode });
    }
    if info.is_file() {
        return Ok(Content::File {
            mode,
            hash: String::new(),
            size: 0,
        });
    }
    Err(unsupported(path))
}

fn unsupported(path: &Path) -> Error {
    Error::invalid(format!(
        "Unsupported storage entry, preserve and resolve it before retrying: {}",
        path.display()
    ))
}

fn digest_file(path: &Path) -> Result<(String, u64)> {
    let mut file = open_regular(path)?;
    let fail = |error| Error::file("read", path, error);
    let length = file.metadata().map_err(fail)?.len();
    let mut buffer = vec![0; usize::try_from(length).unwrap_or(CHUNK).clamp(1, CHUNK)];
    let mut digest = Sha256::new();
    let mut size = 0;
    loop {
        let read = file.read(&mut buffer).map_err(fail)?;
        if read == 0 {
            return Ok((hash::hex(&digest.finalize()), size));
        }
        digest.update(&buffer[..read]);
        size += read as u64;
    }
}

fn copy_file(source: &Path, target: &Path, mode: u32) -> Result<()> {
    let mut input = open_regular(source)?;
    let fail = |error| Error::file("write", target, error);
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut output = options.open(target).map_err(fail)?;
    io::copy(&mut input, &mut output).map_err(fail)?;
    output.sync_all().map_err(fail)?;
    drop(output);
    set_mode(target, mode)
}

fn below(root: &Path, entry: &Entry) -> PathBuf {
    root.join(entry.path.split('/').collect::<PathBuf>())
}

/// Copies one entry into a private tree. The directories are synced and get their modes later.
pub fn copy_entry(source: &Path, target: &Path, entry: &Entry) -> Result<()> {
    let path = below(target, entry);
    match &entry.content {
        Content::Directory { .. } => ensure_directory(&path),
        Content::Symlink { target } => symlink(target, &path),
        Content::File { mode, .. } => copy_file(&below(source, entry), &path, *mode),
    }
}

/// Copies a whole store, on the disk when this returns.
pub fn copy_entries(source: &Path, target: &Path, entries: &[Entry]) -> Result<()> {
    let copy = |entry: &&Entry| copy_entry(source, target, entry);
    let (directories, files): (Vec<_>, Vec<_>) =
        entries.iter().partition(|entry| entry.is_directory());
    directories.iter().try_for_each(copy)?;
    map_concurrent(&files, &copy)?;
    finish_directories(target, &directories)
}

/// Gives directories their modes, the inner ones first, and syncs them.
pub fn finish_directories(root: &Path, entries: &[&Entry]) -> Result<()> {
    for entry in entries.iter().rev() {
        if let Content::Directory { mode } = entry.content {
            let path = below(root, entry);
            set_mode(&path, mode)?;
            sync_directory(&path)?;
        }
    }
    sync_directory(root)
}
