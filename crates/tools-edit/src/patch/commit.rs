//! Writes all files of a patch, or puts back every one it touched.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use fl_base::fs::rename_with_retry;
use fl_base::{Abort, Error, Result};
use fl_tool_util::{Encoding, encode_file_text};

use crate::support::Original;

/// The new state of one path.
pub(super) struct Change {
    pub path: PathBuf,
    /// Where content is written: the file behind `path` when that is a link.
    pub target: PathBuf,
    pub previous: Option<Original>,
    /// `None` removes the file.
    pub content: Option<String>,
    pub encoding: Encoding,
    pub bom_bytes: usize,
    pub mode: Option<u32>,
    /// Whether the model knows all of `content`, not only what it changed.
    pub known: bool,
}

impl Change {
    pub fn removal(path: PathBuf, previous: Original) -> Self {
        Self {
            target: path.clone(),
            path,
            content: None,
            encoding: previous.encoding,
            bom_bytes: previous.bom_bytes,
            mode: previous.mode,
            known: true,
            previous: Some(previous),
        }
    }

    pub fn payload(&self) -> Option<Vec<u8>> {
        let content = self.content.as_deref()?;
        Some(encode_file_text(content, self.encoding, self.bom_bytes))
    }
}

/// Paths that a case-insensitive file system holds as one file share a key.
pub(super) fn path_key(path: &Path) -> PathBuf {
    if cfg!(any(windows, target_os = "macos")) {
        path.to_string_lossy().to_lowercase().into()
    } else {
        path.to_owned()
    }
}

/// A temporary file next to where it will go, removed unless it was renamed.
struct Staged(PathBuf);

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn stage(path: &Path, data: &[u8], mode: Option<u32>) -> io::Result<Staged> {
    let directory = path.parent().unwrap_or(path);
    fs::create_dir_all(directory)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // A file name holds at most 255 bytes.
    let name = fl_base::truncate::cut_head(&name, 100);
    let temp = Staged(directory.join(format!(".{name}.{}.flecten-tmp", fl_base::hash::uuid())));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp.0)?;
    file.write_all(data)?;
    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = mode;
    file.sync_all()?;
    Ok(temp)
}

fn publish(changes: &[Change], staged: &[(usize, Staged)]) -> Result<()> {
    let written: HashSet<_> = staged
        .iter()
        .map(|&(at, _)| path_key(&changes[at].target))
        .collect();
    let remove = |same_file: bool| {
        changes
            .iter()
            .filter(|change| change.content.is_none())
            .filter(|change| written.contains(&path_key(&change.path)) == same_file)
            .try_for_each(|change| {
                fs::remove_file(&change.path)
                    .map_err(|error| Error::file("remove", &change.path, error))
            })
    };
    // Where old and new name are one file, the old one goes first.
    remove(true)?;
    for (at, temp) in staged {
        rename_with_retry(&temp.0, &changes[*at].target)?;
    }
    remove(false)
}

/// Puts the old files back. New files go first: one may be another name of a removed file.
fn roll_back(changes: &[Change]) {
    for change in changes.iter().filter(|change| change.previous.is_none()) {
        let _ = fs::remove_file(&change.target);
    }
    for change in changes {
        let Some(previous) = &change.previous else {
            continue;
        };
        if let Ok(temp) = stage(&change.target, &previous.bytes, previous.mode) {
            let _ = rename_with_retry(&temp.0, &change.target);
        }
    }
}

/// Stages every new content, then moves all into place. Cancelling works until the first move.
pub(super) fn commit(changes: &[Change], signal: &Abort) -> Result<()> {
    signal.check()?;
    let mut staged = Vec::new();
    for (at, change) in changes.iter().enumerate() {
        if let Some(payload) = change.payload() {
            let temp = stage(&change.target, &payload, change.mode)
                .map_err(|error| Error::file("write", &change.path, error))?;
            staged.push((at, temp));
        }
    }
    signal.check()?;
    publish(changes, &staged).inspect_err(|_| roll_back(changes))
}
