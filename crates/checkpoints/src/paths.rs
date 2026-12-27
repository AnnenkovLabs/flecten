//! Workspace paths of checkpoints and the files behind them.

use std::fs::{self, Metadata};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use fl_base::paths::{relative_posix, resolve_from};
use fl_base::{Error, Result};
use fl_ports::codes::checkpoint as codes;

/// Absolute path of a workspace-relative checkpoint path; rejects anything that leaves `cwd`.
pub(crate) fn resolve_inside(cwd: &Path, path: &str) -> Result<PathBuf> {
    let invalid = || {
        Error::new(
            codes::INVALID_PATH,
            format!("Checkpoint path is outside the workspace: {path}"),
        )
    };
    let relative = Path::new(path);
    let rooted = matches!(
        relative.components().next(),
        Some(Component::RootDir | Component::Prefix(_))
    );
    if path.is_empty() || path.contains('\0') || rooted {
        return Err(invalid());
    }
    let absolute = resolve_from(cwd, relative);
    match absolute.strip_prefix(cwd) {
        Ok(inside) if !inside.as_os_str().is_empty() => Ok(absolute),
        _ => Err(invalid()),
    }
}

/// The form of a path that manifests hold: below `cwd`, with `/`.
pub(crate) fn normalize_path(cwd: &Path, path: &str) -> Result<String> {
    let absolute = resolve_inside(cwd, path)?;
    relative_posix(cwd, &absolute).ok_or_else(|| Error::internal("a path left the workspace"))
}

pub(crate) fn lstat_or_none(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(info) => Ok(Some(info)),
        // Nothing is there below a file either.
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(error) => Err(Error::file("read", path, error)),
    }
}

fn symlink_error(path: &str) -> Error {
    Error::new(
        codes::SYMLINK,
        format!("Refusing to follow symbolic link: {path}"),
    )
}

/// A regular file or nothing: links are never followed and folders are never replaced. Links in
/// the folders above the file are refused too.
pub(crate) fn regular_file(cwd: &Path, path: &str) -> Result<(PathBuf, Option<Metadata>)> {
    let absolute = resolve_inside(cwd, path)?;
    let above = absolute
        .parent()
        .and_then(|parent| parent.strip_prefix(cwd).ok());
    let mut current = cwd.to_path_buf();
    for segment in above.into_iter().flat_map(Path::components) {
        current.push(segment);
        match lstat_or_none(&current)? {
            None => break,
            Some(info) if info.is_symlink() => {
                let link = relative_posix(cwd, &current).unwrap_or_default();
                return Err(symlink_error(&link));
            }
            Some(_) => {}
        }
    }
    let info = lstat_or_none(&absolute)?;
    match &info {
        Some(info) if info.is_symlink() => Err(symlink_error(path)),
        Some(info) if !info.is_file() => Err(Error::new(
            codes::NOT_A_FILE,
            format!("Checkpoint path is not a regular file: {path}"),
        )),
        _ => Ok((absolute, info)),
    }
}

/// The permission bits, where the system has them.
pub(crate) fn mode_of(info: &Metadata) -> Option<u32> {
    #[cfg(unix)]
    return Some(std::os::unix::fs::PermissionsExt::mode(&info.permissions()) & 0o777);
    #[cfg(not(unix))]
    {
        // Windows has no permission bits; these are what other runtimes report there.
        let mode = if info.permissions().readonly() {
            0o444
        } else {
            0o666
        };
        Some(mode)
    }
}
