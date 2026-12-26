//! Where the entries of an archive may go: nothing is written or linked outside the target.

use std::path::{Path, PathBuf};

use fl_base::paths::resolve_from;
use fl_base::{Error, Result};

/// A symbolic link an archive holds: where it is, and the text it points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub path: PathBuf,
    pub to: String,
}

fn inside(path: &Path, target: &Path) -> bool {
    path != target && path.starts_with(target)
}

/// The place of an entry under the target; a path that leaves it is refused.
pub fn entry_path(target: &Path, name: &str) -> Result<PathBuf> {
    let target = resolve_from(Path::new("/"), target);
    let path = resolve_from(&target, Path::new(name));
    if !inside(&path, &target) {
        return Err(Error::invalid(format!("Unsafe path in the zip: {name}")));
    }
    Ok(path)
}

#[cfg(unix)]
fn link(to: &str, path: &Path, _end: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(to, path)
}

#[cfg(windows)]
fn link(to: &str, path: &Path, end: &Path) -> std::io::Result<()> {
    let made = if end.is_dir() {
        std::os::windows::fs::symlink_dir(to, path)
    } else {
        std::os::windows::fs::symlink_file(to, path)
    };
    // Windows allows links only to administrators and in developer mode.
    match made {
        Err(_) if end.is_file() => std::fs::copy(end, path).map(drop),
        other => other,
    }
}

/// Links come last, so that no file is ever written through one. None may lead out of the target.
pub fn place_links(target: &Path, links: &[Link]) -> Result<()> {
    let target = resolve_from(Path::new("/"), target);
    let unsafe_link = |path: &Path| {
        let name = path.strip_prefix(&target).unwrap_or(path);
        Error::invalid(format!("Unsafe link in the zip: {}", name.display()))
    };
    let end_of =
        |item: &Link| resolve_from(item.path.parent().unwrap_or(&target), Path::new(&item.to));
    for item in links {
        if Path::new(&item.to).has_root() || !inside(&end_of(item), &target) {
            return Err(unsafe_link(&item.path));
        }
    }
    for item in links {
        link(&item.to, &item.path, &end_of(item))
            .map_err(|error| Error::file("link", &item.path, error))?;
    }
    // A link that goes through another one can end somewhere else than its text says.
    let root = fl_base::paths::real_path(&target)
        .map_err(|error| Error::file("resolve", &target, error))?;
    for item in links {
        let real = fl_base::paths::real_path(&item.path)
            .map_err(|error| Error::file("resolve", &item.path, error))?;
        if !inside(&real, &root) {
            return Err(unsafe_link(&item.path));
        }
    }
    Ok(())
}
