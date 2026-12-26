//! What a background run writes down for the next one.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use fl_atlas::lines::DAY;
use fl_base::{Abort, Error, Result, fs, task, time};

use crate::lock;

const KEPT: i64 = 14 * DAY;

/// The checkpoints of one watch, one file each, below a folder per day.
pub(crate) struct Notes {
    root: PathBuf,
    /// What the run told the line. It may report once.
    report: Mutex<Option<String>>,
}

/// Names in a folder that are folders, or files.
fn names(folder: &Path, folders: bool) -> Result<Vec<String>> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(Error::file("read", folder, error)),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        if (folders && kind.is_dir()) || (!folders && kind.is_file()) {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    Ok(names)
}

fn list(root: &Path) -> Result<Vec<String>> {
    let mut paths = Vec::new();
    for day in names(root, true)? {
        let files = names(&root.join(&day), false)?;
        paths.extend(files.into_iter().map(|file| format!("{day}/{file}")));
    }
    Ok(paths)
}

fn clean(root: &Path) -> Result<()> {
    let now = time::now_ms();
    for path in list(root)? {
        let file = root.join(path);
        let changed = std::fs::metadata(&file)?.modified();
        let changed = time::epoch_ms(changed.unwrap_or_else(|_| SystemTime::now()));
        if now - changed > KEPT {
            std::fs::remove_file(&file).map_err(|error| Error::file("delete", &file, error))?;
        }
    }
    Ok(())
}

impl Notes {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            report: Mutex::default(),
        }
    }

    /// Paths of the checkpoints, oldest first.
    pub async fn list(&self) -> Result<Vec<String>> {
        let root = self.root.clone();
        task::blocking("lines.notes", Box::new(move || list(&root))).await
    }

    pub async fn read(&self, path: &str) -> Result<String> {
        if !self.list().await?.iter().any(|known| known == path) {
            return Err(Error::invalid("Choose a checkpoint from list."));
        }
        let file = self.root.join(path);
        let read = move || {
            let bytes = std::fs::read(&file).map_err(|error| Error::file("read", &file, error))?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        };
        task::blocking("lines.notes", Box::new(read)).await
    }

    /// Writes a checkpoint and gives its path.
    pub async fn checkpoint(&self, text: String, signal: &Abort) -> Result<String> {
        let now = time::now_ms();
        let minute = time::local_date_time(now)
            .replacen(' ', "/", 1)
            .replacen(':', "-", 1);
        // Zones differ by whole minutes, so the second is the same everywhere.
        let second = now.div_euclid(1000).rem_euclid(60);
        let name = format!("{minute}-{second:02}.md");
        fs::write_atomic(
            &self.root.join(&name),
            text.into_bytes(),
            Some(0o600),
            signal,
        )
        .await?;
        Ok(name)
    }

    /// Takes the report of the run. A second one is refused.
    pub fn report(&self, text: String) -> Result<()> {
        let mut report = lock(&self.report);
        if report.is_some() {
            return Err(Error::invalid("Only one report per run."));
        }
        *report = Some(text);
        Ok(())
    }

    pub fn reported(&self) -> Option<String> {
        lock(&self.report).clone()
    }

    /// Deletes checkpoints older than two weeks of every watch below `folder`.
    pub async fn clean_all(folder: PathBuf) -> Result<()> {
        let clean = move || {
            for watch in names(&folder, true)? {
                clean(&folder.join(watch))?;
            }
            Ok(())
        };
        task::blocking("lines.notes", Box::new(clean)).await
    }
}
