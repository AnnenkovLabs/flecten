use std::path::Path;

use fl_base::paths::canonical_path;
use fl_base::{Error, Result, hash};
use fl_proto_services::server::ProjectLocation;

use crate::problem::{ProblemCode, refuse};

/// A stable address of a folder: the same canonical path always gives the same id.
pub fn workspace_id(canonical_cwd: &str) -> String {
    format!("ws_{}", hash::stable_id(canonical_cwd, 16))
}

/// The one spelling of a folder and its id. `location` is nothing for a folder of this computer.
pub(crate) fn checked_folder(
    cwd: String,
    location: Option<&ProjectLocation>,
) -> Result<(String, String)> {
    let is_absolute = match location {
        Some(_) => is_absolute_anywhere(&cwd),
        None => Path::new(&cwd).is_absolute() && !cwd.contains('\0'),
    };
    if !is_absolute {
        return Err(invalid("cwd must be an absolute path"));
    }
    let Some(location) = location else {
        let cwd = existing_directory(&cwd)?;
        let id = workspace_id(&cwd);
        return Ok((cwd, id));
    };
    let id = workspace_id(&format!("{}:{cwd}", String::from(location.clone())));
    Ok((cwd, id))
}

pub(crate) fn invalid(message: &str) -> Error {
    refuse(422, ProblemCode::InvalidWorkspace, message)
}

/// The one spelling of a folder of this computer.
fn existing_directory(path: &str) -> Result<String> {
    canonical_path(Path::new(path))
        .ok()
        .filter(|canonical| canonical.is_dir())
        .and_then(|canonical| canonical.into_os_string().into_string().ok())
        .ok_or_else(|| invalid("cwd is not an existing directory"))
}

/// The path is of another computer, which may run another system: `/home/me`, `\\server\share` or `C:\Users\me`.
fn is_absolute_anywhere(path: &str) -> bool {
    match path.as_bytes() {
        [b'/' | b'\\', ..] => true,
        [drive, b':', b'/' | b'\\', ..] => drive.is_ascii_alphabetic(),
        _ => false,
    }
}
