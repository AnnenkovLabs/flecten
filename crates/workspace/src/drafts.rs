//! Unsaved text of the editor, kept outside the project so that it survives the window.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::fs::write_atomic_sync;
use fl_base::{BoxFuture, Error, Result, hash};
use fl_ports::is_env_file;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::preview::{PREVIEW_BYTES, TOO_LARGE};

/// The text of a changed document and the hash of the file it was changed from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub path: String,
    pub text: String,
    pub hash: String,
}

/// Keeps the draft of `path`, or removes it when there is no text.
#[derive(Deserialize)]
struct Keep {
    path: String,
    text: Option<String>,
    hash: Option<String>,
}

fn kept_at(folder: &Path, path: &str) -> PathBuf {
    folder.join(format!("{}.json", hash::sha256_hex(path.as_bytes())))
}

fn keep(folder: &Path, command: Keep) -> Result<()> {
    crate::check_path(&command.path)?;
    let file = kept_at(folder, &command.path);
    let name = Path::new(&command.path).file_name().unwrap_or_default();
    // Secrets are not copied out of the file that holds them.
    let secret = is_env_file(&name.to_string_lossy());
    match (command.text, command.hash) {
        (Some(text), Some(hash)) if !secret => {
            if text.len() > PREVIEW_BYTES {
                return Err(Error::invalid(TOO_LARGE));
            }
            let draft = Draft {
                path: command.path,
                text,
                hash,
            };
            let data =
                serde_json::to_vec(&draft).map_err(|error| Error::internal(error.to_string()))?;
            write_atomic_sync(&file, &data, Some(0o600))
        }
        _ => match fs::remove_file(&file) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(Error::file("remove", &file, error))
            }
            _ => Ok(()),
        },
    }
}

fn list(folder: &Path) -> Result<Vec<Draft>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(Error::file("read", folder, error)),
    };
    let mut drafts: Vec<Draft> = entries
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|end| end == "json"))
        // One that cannot be read must not hide the others.
        .filter_map(|entry| fs::read(entry.path()).ok())
        .filter_map(|data| fl_base::json::from_slice(&data).ok())
        .collect();
    drafts.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(drafts)
}

/// Runs `{path, text?, hash?}` on the drafts of one project, which live in `folder`.
pub fn keep_draft(folder: PathBuf, input: Value) -> BoxFuture<'static, Result<()>> {
    crate::on_disk(move || keep(&folder, crate::command(input, "draft")?))
}

/// The drafts kept in `folder`.
pub fn list_drafts(folder: PathBuf) -> BoxFuture<'static, Result<Vec<Draft>>> {
    crate::on_disk(move || list(&folder))
}
