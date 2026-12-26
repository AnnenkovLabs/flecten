//! Copies a chat out of the workspace.

use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use fl_base::fs::{create_dir_durable, open_regular, rename_with_retry};
use fl_base::paths::{SessionPaths, session_paths};
use fl_base::{BoxFuture, Error, Result, codes, hash, task};
use fl_store::events::assert_session_id;

/// Copies the journal and the attachments of a session into a folder of its own, which appears
/// only when it is complete. Gives the path of the copied journal.
pub fn export_session(cwd: &Path, session_id: &str) -> BoxFuture<'static, Result<PathBuf>> {
    let (cwd, id) = (cwd.to_owned(), session_id.to_owned());
    task::blocking("session export", Box::new(move || export(&cwd, &id)))
}

fn export(cwd: &Path, id: &str) -> Result<PathBuf> {
    assert_session_id(id)?;
    let source = session_paths(cwd, id)?;
    let sessions = source.session.parent().unwrap_or(&source.root);
    let state = sessions.parent().unwrap_or(&source.root);
    require_directory(state)?;
    require_directory(sessions)?;
    let exports = state.join("exports");
    create_dir_durable(&exports, Some(0o700))?;
    require_directory(&exports)?;
    close_to_others(&exports)?;
    require_directory(&source.session)?;
    let name = format!("{id}-{}", hash::uuid());
    let temporary = exports.join(format!("{name}.tmp"));
    let destination = exports.join(name);
    create_dir_durable(&temporary, Some(0o700))?;
    let copied = copy_session(&source, &temporary)
        .and_then(|()| rename_with_retry(&temporary, &destination));
    if let Err(error) = copied {
        // What failed is more important than a rest that could not be removed.
        let _ = fs::remove_dir_all(&temporary);
        return Err(error);
    }
    Ok(destination.join("events.jsonl"))
}

fn copy_session(source: &SessionPaths, target: &Path) -> Result<()> {
    copy_regular(&source.events, &target.join("events.jsonl"))?;
    let from = &source.attachments;
    if let Err(error) = fs::symlink_metadata(from)
        && error.kind() == io::ErrorKind::NotFound
    {
        return Ok(());
    }
    require_directory(from)?;
    let to = target.join("attachments");
    create_dir_durable(&to, Some(0o700))?;
    let fail = |error| Error::file("read", from, error);
    for entry in fs::read_dir(from).map_err(fail)? {
        let entry = entry.map_err(fail)?;
        if !entry.file_type().map_err(fail)?.is_file() {
            return Err(Error::invalid(
                "Session export rejects non-regular attachments.",
            ));
        }
        copy_regular(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

fn copy_regular(source: &Path, target: &Path) -> Result<()> {
    let info = fs::symlink_metadata(source).map_err(|error| Error::file("read", source, error))?;
    if info.is_symlink() {
        return Err(Error::invalid("Session export rejects symbolic links."));
    }
    let input = open_regular(source).map_err(|error| {
        if error.code != codes::NOT_A_FILE {
            return error;
        }
        Error::invalid("Session export accepts regular files only.")
    })?;
    // A journal may grow meanwhile; the copy ends where it ended at the start.
    let size = input
        .metadata()
        .map_err(|error| Error::file("read", source, error))?
        .len();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let fail = |error| Error::file("write", target, error);
    let mut output = options.open(target).map_err(fail)?;
    let copied = io::copy(&mut input.take(size), &mut output).map_err(fail)?;
    if copied < size {
        return Err(Error::invalid("Session source changed during export."));
    }
    Ok(())
}

fn require_directory(path: &Path) -> Result<()> {
    let info = fs::symlink_metadata(path).map_err(|error| Error::file("read", path, error))?;
    if info.is_dir() {
        return Ok(());
    }
    Err(Error::invalid("Session export rejects symbolic links."))
}

#[cfg(unix)]
fn close_to_others(directory: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(directory, fs::Permissions::from_mode(0o700))
        .map_err(|error| Error::file("protect", directory, error))
}

#[cfg(not(unix))]
fn close_to_others(_directory: &Path) -> Result<()> {
    Ok(())
}
