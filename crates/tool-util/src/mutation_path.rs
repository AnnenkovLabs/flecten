//! The path a write may go to: never through a link that leads out of the workspace.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::error::codes;
use fl_base::paths::canonical_existing_path;
use fl_base::{Error, Result};

use crate::paths::{ensure_inside, is_inside, resolve_tool_path, windows_reserved_path_error};

fn escapes(input: &str) -> Error {
    Error::new(
        codes::PERMISSION_DENIED,
        format!("Refusing to follow a symbolic link outside the workspace: {input}"),
    )
}

fn missing(error: &Error) -> bool {
    error
        .io_error()
        .is_some_and(|io| io.kind() == ErrorKind::NotFound)
}

/// The file a path leads to. A change is written there, so that a link stays a link.
pub fn link_target(path: &Path) -> PathBuf {
    let link = fs::symlink_metadata(path).is_ok_and(|info| info.file_type().is_symlink());
    link.then(|| canonical_existing_path(path).ok())
        .flatten()
        .unwrap_or_else(|| path.to_owned())
}

/// Resolves `input` for a change and refuses reserved names and links that leave `cwd` and `roots`.
pub fn mutation_path(
    cwd: &Path,
    input: &str,
    why: Option<&str>,
    roots: &[PathBuf],
) -> Result<PathBuf> {
    if let Some(reserved) = windows_reserved_path_error(input, cfg!(windows)) {
        return Err(Error::invalid(reserved));
    }
    let path = resolve_tool_path(cwd, input);
    ensure_inside(cwd, &path, why, roots)?;
    // The nearest part of the folder that exists must really be inside.
    let mut current = path.parent().unwrap_or(&path);
    loop {
        if !is_inside(cwd, current, roots) {
            return Err(escapes(input));
        }
        match canonical_existing_path(current) {
            Ok(real) if is_inside(cwd, &real, roots) => break,
            Ok(_) => return Err(escapes(input)),
            Err(error) if missing(&error) => match current.parent() {
                Some(parent) => current = parent,
                None => break,
            },
            Err(error) => return Err(error),
        }
    }
    match fs::symlink_metadata(&path) {
        Ok(info) if info.file_type().is_symlink() => {
            if !is_inside(cwd, &canonical_existing_path(&path)?, roots) {
                return Err(escapes(input));
            }
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(Error::file("inspect", &path, error)),
    }
    Ok(path)
}
