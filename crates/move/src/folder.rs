//! Folders of a move: where its package lies and where a chat may arrive.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::paths::{ProjectTrust, canonical_path, set_project_trust};
use fl_base::{BoxFuture, Error, Result};
use fl_proto_services::moves::move_id;
use fl_store::storage_migration::inspect_storage_migration;

/// What Flecten keeps in a project folder, under its present and former names.
pub const STATE_FOLDERS: [&str; 4] = [
    ".flecten",
    ".flecten-scratch",
    ".flecten-migration",
    ".liquid",
];

/// Where the package of a move lies on the computer that runs the command.
pub fn moves_dir(profile: &Path, id: &str) -> Result<PathBuf> {
    move_id(id, "", "moveId")
        .map_err(|issue| Error::invalid(format!("moveId: {}", issue.message)))?;
    Ok(profile.join("moves").join(id))
}

/// Says that the folder at the target was made for this move.
pub fn folder_record(profile: &Path, id: &str) -> Result<PathBuf> {
    let mut path = moves_dir(profile, id)?.into_os_string();
    path.push(".folder.json");
    Ok(path.into())
}

/// Makes `path`, or the first of `path-2`, `path-3` that is still free.
pub fn new_folder(path: &Path) -> Result<PathBuf> {
    let mut number = 1;
    loop {
        let mut next = path.as_os_str().to_owned();
        if number > 1 {
            next.push(format!("-{number}"));
        }
        let next = PathBuf::from(next);
        match fs::create_dir(&next) {
            Ok(()) => return canonical_path(&next),
            Err(error) if error.kind() == ErrorKind::AlreadyExists && number <= 1000 => number += 1,
            Err(error) => return Err(Error::file("create", &next, error)),
        }
    }
}

/// Lists a folder a chat was moved into as the person's trusted project.
pub fn remember_folder<'a>(profile: &'a Path, path: &'a Path) -> BoxFuture<'a, Result<()>> {
    Box::pin(async move {
        // Accepts the empty data folder now: listing the project creates one the runtime would not
        // trust.
        inspect_storage_migration(&[path.to_owned()]).await?;
        // The person chose to move their own project.
        set_project_trust(profile, path, ProjectTrust::Trusted)?;
        Ok(())
    })
}

/// Nothing but Git, state without a chat and empty folders: nobody put anything there by hand.
pub fn bare(path: &Path) -> Result<bool> {
    let read = |path: &Path| fs::read_dir(path).map_err(|error| Error::file("read", path, error));
    for entry in read(path)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == ".flecten" {
            // Every chat has its own folder there; the list of them is a file that exists without any.
            let sessions = fs::read_dir(entry.path().join("sessions"));
            let chats = sessions.into_iter().flatten().flatten();
            if chats
                .into_iter()
                .any(|chat| chat.file_type().is_ok_and(|kind| kind.is_dir()))
            {
                return Ok(false);
            }
            continue;
        }
        if name == ".git" || STATE_FOLDERS.contains(&name.as_ref()) {
            continue;
        }
        if !entry.file_type()?.is_dir() || !bare(&entry.path())? {
            return Ok(false);
        }
    }
    Ok(true)
}
