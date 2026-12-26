//! Two stores become one. Only journals where one is the start of the other and the list of
//! sessions can be merged; any other difference is a conflict for the user.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use fl_base::fs::read_text;
use fl_base::redact::Redactor;
use fl_base::{Error, Result, hash, json};
use fl_events::storage::SessionSummary;
use serde::{Deserialize, Serialize};

use super::files::{PRIVATE_FILE, durable_write};
use super::manifest::{
    Content, Entry, Scope, compare_paths, copy_entry, finish_directories, is_rebuildable, manifest,
};
use super::state::{Source, Transaction};
use crate::concurrent::map_concurrent;
use crate::events::{SESSION_INDEX_VERSION, check_summary, each_line, is_known, parse_line};

const INDEX: &str = "sessions/index.json";
const MAX_INDEX: u64 = 512 * 1024 * 1024;

/// Where an entry of the merged store comes from.
#[derive(Clone)]
struct Selection {
    entry: Entry,
    /// The backup that holds it.
    backup: PathBuf,
    /// The text of a file that is written anew.
    text: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct IndexFile {
    version: u32,
    sessions: Vec<SessionSummary>,
}

fn is_journal(path: &str) -> bool {
    let mut parts = path.split('/');
    parts.next() == Some("sessions")
        && parts.nth(1) == Some("events.jsonl")
        && parts.next().is_none()
}

fn backup(state: &Transaction, source: &Source) -> PathBuf {
    state.paths().originals.join(source.name.as_str())
}

fn conflict(state: &Transaction, path: &str) -> Error {
    let paths = state.paths();
    Error::invalid(format!(
        "Storage conflict at {path}. Neither version was overwritten. Compare saved copies in {}, resolve the conflicting files in {} and {}, then retry. Keep saved copies unchanged.",
        paths.originals.display(),
        paths.current.display(),
        paths.legacy.display()
    ))
}

/// Whether `long` starts with everything in `short` and both end with a whole line.
fn continues(short: &Path, long: &Path) -> Result<bool> {
    let compare = || {
        let (mut short, mut long) = (File::open(short)?, File::open(long)?);
        for file in [&mut short, &mut long] {
            let mut last = *b"\n";
            if file.metadata()?.len() > 0 {
                file.seek(SeekFrom::End(-1))?;
                file.read_exact(&mut last)?;
                file.rewind()?;
            }
            if last != *b"\n" {
                return Ok(false);
            }
        }
        let length = short.metadata()?.len();
        let (mut left, mut right) = (BufReader::new(short), BufReader::new(long).take(length));
        let (mut one, mut other) = ([0; 32 * 1024], [0; 32 * 1024]);
        loop {
            let read = left.read(&mut one)?;
            if read == 0 {
                return Ok(true);
            }
            right.read_exact(&mut other[..read])?;
            if one[..read] != other[..read] {
                return Ok(false);
            }
        }
    };
    compare().map_err(|error| Error::file("compare", short, error))
}

fn has_whole_events(journal: &Path) -> Result<bool> {
    let redactor = Redactor::new(&[]);
    let mut whole = true;
    each_line(journal, &mut |number, line| {
        whole &= parse_line(&redactor, line, number).is_ok_and(|line| is_known(&line.event));
        Ok(())
    })?;
    Ok(whole)
}

/// The longer of two journals, when it only continues the other one.
fn longer_journal(state: &Transaction, current: Selection, next: Selection) -> Result<Selection> {
    let size = |selection: &Selection| match selection.entry.content {
        Content::File { size, .. } => size,
        _ => 0,
    };
    let (short, long) = if size(&current) <= size(&next) {
        (current, next)
    } else {
        (next, current)
    };
    let path = |selection: &Selection| selection.backup.join(&selection.entry.path);
    if continues(&path(&short), &path(&long))? && has_whole_events(&path(&long))? {
        return Ok(long);
    }
    Err(conflict(state, &long.entry.path))
}

/// One list with the sessions of all; the first store wins. Nothing when no list can be read.
fn merged_index(state: &Transaction, indexes: Vec<Selection>) -> Result<Option<Selection>> {
    let mut sessions: Vec<SessionSummary> = Vec::new();
    for selection in &indexes {
        if !matches!(selection.entry.content, Content::File { .. }) {
            return Err(conflict(state, INDEX));
        }
        let text = read_text(&selection.backup.join(INDEX), MAX_INDEX).unwrap_or_default();
        let Ok(mut file) = json::parse_as::<IndexFile>(&text) else {
            continue;
        };
        let whole = file
            .sessions
            .iter_mut()
            .all(|session| check_summary(session).is_ok());
        if file.version == SESSION_INDEX_VERSION && whole {
            sessions.append(&mut file.sessions);
        }
    }
    let mut seen = std::collections::HashSet::new();
    sessions.retain(|session| seen.insert(session.id.clone()));
    let Some(first) = indexes.into_iter().next().filter(|_| !sessions.is_empty()) else {
        return Ok(None);
    };
    let file = IndexFile {
        version: SESSION_INDEX_VERSION,
        sessions,
    };
    let text = serde_json::to_string_pretty(&file)? + "\n";
    let content = Content::File {
        mode: PRIVATE_FILE,
        hash: hash::sha256_hex(text.as_bytes()),
        size: text.len() as u64,
    };
    Ok(Some(Selection {
        entry: Entry {
            path: INDEX.to_owned(),
            content,
        },
        backup: first.backup,
        text: Some(text),
    }))
}

/// What the merged store holds, by path.
fn plan(state: &Transaction) -> Result<Vec<Selection>> {
    let mut selected: HashMap<String, Selection> = HashMap::new();
    let mut indexes = Vec::new();
    for source in &state.sources {
        let backup = backup(state, source);
        for entry in source
            .entries
            .iter()
            .filter(|entry| !is_rebuildable(&entry.path))
        {
            let next = Selection {
                entry: entry.clone(),
                backup: backup.clone(),
                text: None,
            };
            if entry.path == INDEX {
                indexes.push(next);
                continue;
            }
            let Some(current) = selected.remove(&entry.path) else {
                selected.insert(entry.path.clone(), next);
                continue;
            };
            let kept = match (&current.entry.content, &entry.content) {
                (Content::Directory { .. }, Content::Directory { .. }) => current,
                (Content::Symlink { target: one }, Content::Symlink { target: other })
                    if one == other =>
                {
                    current
                }
                (
                    Content::File {
                        hash: one,
                        size: length,
                        ..
                    },
                    Content::File {
                        hash: other, size, ..
                    },
                ) if one == other && length == size => current,
                (Content::File { .. }, Content::File { .. }) if is_journal(&entry.path) => {
                    longer_journal(state, current, next)?
                }
                _ => return Err(conflict(state, &entry.path)),
            };
            selected.insert(entry.path.clone(), kept);
        }
    }
    let index = if indexes.len() > 1 {
        merged_index(state, indexes)?
    } else {
        indexes.pop()
    };
    let mut selections: Vec<Selection> = selected.into_values().chain(index).collect();
    selections.sort_by(|left, right| compare_paths(&left.entry.path, &right.entry.path));
    Ok(selections)
}

/// Writes the merged store into the staging folder and gives its manifest.
pub fn build_merged(state: &Transaction) -> Result<Vec<Entry>> {
    let selections = plan(state)?;
    let target = state.paths().staging;
    let (directories, files): (Vec<_>, Vec<_>) = selections
        .iter()
        .partition(|selection| selection.entry.is_directory());
    let write = |selection: &&Selection| match &selection.text {
        Some(text) => durable_write(&target.join(&selection.entry.path), text),
        None => copy_entry(&selection.backup, &target, &selection.entry),
    };
    directories.iter().try_for_each(write)?;
    map_concurrent(&files, &write)?;
    let directories: Vec<&Entry> = directories
        .iter()
        .map(|selection| &selection.entry)
        .collect();
    finish_directories(&target, &directories)?;

    let actual = manifest(&target, Scope::Full)?;
    let mut sorted: Vec<&Entry> = actual.iter().collect();
    sorted.sort_by(|left, right| compare_paths(&left.path, &right.path));
    if sorted
        .into_iter()
        .eq(selections.iter().map(|selection| &selection.entry))
    {
        return Ok(actual);
    }
    let target = target.display();
    Err(Error::invalid(format!(
        "Merged storage verification failed at {target}"
    )))
}
