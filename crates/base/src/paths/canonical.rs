use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

use crate::{Error, Result};

/// `path` made absolute against the current directory, without `.` and `..`. Reads no links.
pub fn resolve(path: &Path) -> PathBuf {
    match std::env::current_dir() {
        Ok(base) => resolve_from(&base, path),
        Err(_) => normalize(path),
    }
}

/// `resolve` against another absolute directory.
pub fn resolve_from(base: &Path, path: &Path) -> PathBuf {
    normalize(&base.join(path))
}

fn normalize(path: &Path) -> PathBuf {
    let mut output = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            // The parent of the root is the root.
            Component::ParentDir => drop(output.pop()),
            part => output.push(part),
        }
    }
    output
}

/// The real path of something that exists, links resolved.
pub fn canonical_existing_path(path: &Path) -> Result<PathBuf> {
    real_path(path).map_err(|error| Error::file("resolve", path, error))
}

/// The real path of `path`, whose end may not exist yet: links in the part that exists are resolved,
/// also those of the system such as `/var` on macOS and junctions on Windows. A link to a missing
/// target gives the path of the link. Fails when a part cannot be read or is no directory.
pub fn canonical_path(path: &Path) -> Result<PathBuf> {
    let path = resolve(path);
    let mut existing = path.as_path();
    let mut missing = Vec::new();
    loop {
        match real_path(existing) {
            Ok(mut real) => {
                real.extend(missing.iter().rev());
                return Ok(real);
            }
            Err(error) => match (error.kind(), existing.parent(), existing.file_name()) {
                (ErrorKind::NotFound, Some(parent), Some(name)) => {
                    missing.push(name);
                    existing = parent;
                }
                _ => return Err(Error::file("resolve", &path, error)),
            },
        }
    }
}

/// `fs::canonicalize` in the form every other path has: compare a real path only with one from here.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path)
}

/// Darwin can refuse to resolve a socket. Its name is resolved then without opening it.
#[cfg(target_os = "macos")]
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    use std::os::unix::fs::FileTypeExt;
    let error = match fs::canonicalize(path) {
        Err(error) if error.raw_os_error() == Some(libc::EOPNOTSUPP) => error,
        result => return result,
    };
    let mut path = path.to_owned();
    for _ in 0..40 {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            break;
        };
        let parent = fs::canonicalize(parent)?;
        let candidate = parent.join(name);
        let kind = fs::symlink_metadata(&candidate)?.file_type();
        if kind.is_socket() {
            return Ok(candidate);
        }
        if !kind.is_symlink() {
            break;
        }
        path = parent.join(fs::read_link(&candidate)?);
    }
    Err(error)
}

/// Windows answers with the `\\?\` form, which most programs do not take.
#[cfg(windows)]
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    let real = fs::canonicalize(path)?;
    let Some(text) = real.to_str() else {
        return Ok(real);
    };
    Ok(
        match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
            (Some(share), _) => PathBuf::from(format!(r"\\{share}")),
            (None, Some(plain)) if plain.as_bytes().get(1) == Some(&b':') => PathBuf::from(plain),
            _ => real,
        },
    )
}

/// `path` below `root` with `/` between its parts, or nothing when it is not below it.
pub fn relative_posix(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
    Some(parts.join("/"))
}
