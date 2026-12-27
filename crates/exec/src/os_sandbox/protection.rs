//! Files that a command must not change or read, wherever it may write.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

use fl_base::paths::{canonical_existing_path, canonical_path, resolve_from};
use fl_ports::{
    DEFAULT_PROTECTED_READ_PREFIXES, DEFAULT_PROTECTED_WRITE_PREFIXES, OsSandbox, browser_folder,
    is_env_file, permission_path,
};

use super::{Arguments, is_inside, unique};

/// Folders with the files of others or with what a build made.
const DEPENDENCIES: [&str; 9] = [
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".venv",
    "venv",
    "vendor",
];
const MAX_ENTRIES: usize = 20_000;

pub(super) struct Protection {
    pub read_only: Vec<PathBuf>,
    pub read_denied: Vec<PathBuf>,
}

/// Follows links at each start of a command, since they can change in between.
pub(super) fn protection(policy: &OsSandbox) -> Protection {
    let roots = || {
        [&policy.workspace_root]
            .into_iter()
            .chain(&policy.writable_paths)
    };
    let collect = |prefixes: &[&str], paths: &[PathBuf]| {
        let defaults = roots().flat_map(|root| {
            prefixes
                .iter()
                .flat_map(|prefix| with_target(permission_path(prefix, root)))
        });
        let given = paths.iter().flat_map(|path| {
            with_target(permission_path(
                &path.to_string_lossy(),
                &policy.workspace_root,
            ))
        });
        unique(defaults.chain(given))
    };
    // Neither the whole computer nor the temporary folder is a project.
    let projects = roots().filter(|root| root.parent().is_some() && *root != Path::new("/tmp"));
    let mut read_denied = env_files(projects);
    let mut read_only = policy.read_only_paths.clone();
    read_only.extend_from_slice(&read_denied);
    read_denied.push(browser_folder());
    read_denied.extend_from_slice(&policy.read_denied_paths);
    Protection {
        read_only: collect(&DEFAULT_PROTECTED_WRITE_PREFIXES, &read_only),
        read_denied: collect(&DEFAULT_PROTECTED_READ_PREFIXES, &read_denied),
    }
}

/// The environment files below `roots`, the shallow ones first.
/// shortcut: the search ends after `MAX_ENTRIES` names, so a deep file of a huge project stays
/// visible to commands; list the ignored files with git if that ever matters.
fn env_files<'a>(roots: impl Iterator<Item = &'a PathBuf>) -> Vec<PathBuf> {
    let mut folders: VecDeque<PathBuf> = roots.cloned().collect();
    let mut found = Vec::new();
    let mut left = MAX_ENTRIES;
    while let Some(folder) = folders.pop_front() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            if left == 0 {
                return found;
            }
            left -= 1;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if is_folder && !DEPENDENCIES.contains(&&*name) {
                folders.push_back(entry.path());
            } else if !is_folder && is_env_file(&name) {
                found.push(entry.path());
            }
        }
    }
    found
}

/// A place that commands do not see, and the opened folders and sockets in it.
pub(super) struct Closed {
    pub path: PathBuf,
    pub opened: Vec<PathBuf>,
}

impl Closed {
    /// Whether `path` stays out of sight.
    fn hides(&self, path: &Path) -> bool {
        path.starts_with(&self.path) && !self.opened.iter().any(|open| path.starts_with(open))
    }
}

/// The closed places nobody opened. Opening a folder around such a place does not open the place;
/// a socket is the exception, because only folders can be asked for.
pub(super) fn closed(policy: &OsSandbox) -> Vec<Closed> {
    let real = |path: &PathBuf| canonical_existing_path(path).ok();
    let mut opened: Vec<PathBuf> = [&policy.workspace_root]
        .into_iter()
        .chain(&policy.writable_paths)
        .filter_map(real)
        .collect();
    opened.sort();
    let opens = |place: &PathBuf| {
        let folder = place.parent().filter(|_| !place.is_dir());
        opened
            .iter()
            .any(|open| open == place || Some(open.as_path()) == folder && is_socket(place))
    };
    unique(policy.closed_paths.iter().filter_map(real))
        .into_iter()
        .filter(|place| !opens(place))
        .map(|path| Closed {
            opened: opened
                .iter()
                .filter(|open| is_inside(open, &path))
                .cloned()
                .collect(),
            path,
        })
        .collect()
}

fn is_socket(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        fs::metadata(path).is_ok_and(|info| info.file_type().is_socket())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

/// The path and the place its links lead to, even when nothing is there yet.
fn with_target(path: PathBuf) -> Vec<PathBuf> {
    let target = if path.exists() {
        // macOS refuses to resolve places such as /private/var/root; the path itself is protected.
        canonical_existing_path(&path).ok()
    } else {
        fs::read_link(&path).ok().map(|target| {
            let target = resolve_from(path.parent().unwrap_or(&path), &target);
            canonical_path(&target).unwrap_or(target)
        })
    };
    [path].into_iter().chain(target).collect()
}

/// Binds the protected places back. `writable_again` are folders inside a read-only place that
/// stay writable, such as /var/tmp when everything is open.
pub(super) fn bubblewrap_arguments(
    policy: &OsSandbox,
    writable_again: &[PathBuf],
    args: &mut Arguments,
) {
    let protection = protection(policy);
    let closed = closed(policy);
    for place in &closed {
        if place.opened.is_empty() {
            hide(&place.path, args);
            continue;
        }
        args.paths("--tmpfs", &[&place.path]);
        for open in &place.opened {
            args.paths("--bind", &[open, open]);
        }
        args.paths("--remount-ro", &[&place.path]);
    }
    // What is out of sight has no place to mount onto, and mounting it would show it again.
    let mount_target = |path: &Path| {
        mount_target(path).filter(|target| !closed.iter().any(|place| place.hides(target)))
    };
    let mut read_only: Vec<PathBuf> = Vec::new();
    let bind = |path: &Path, read_only: &mut Vec<PathBuf>, args: &mut Arguments| {
        if let Some(target) = mount_target(path).filter(|target| !read_only.contains(target)) {
            args.paths("--ro-bind", &[&target, &target]);
            read_only.push(target);
        }
    };
    // Places around a writable folder come first, so that the protected files of that folder, such
    // as the `.git` of a project, are read-only again after it.
    let (around, others): (Vec<_>, Vec<_>) = protection
        .read_only
        .iter()
        .partition(|path| writable_again.iter().any(|root| root.starts_with(path)));
    for path in around {
        bind(path, &mut read_only, args);
    }
    for path in writable_again {
        if let Some(target) = mount_target(path)
            && read_only.iter().any(|root| is_inside(&target, root))
        {
            args.paths("--bind", &[&target, &target]);
        }
    }
    for path in others {
        bind(path, &mut read_only, args);
    }
    let denied = protection
        .read_denied
        .iter()
        .filter_map(|path| mount_target(path));
    for target in unique(denied) {
        hide(&target, args);
    }
}

/// An empty folder or file in the place of `target`.
pub(super) fn hide(target: &Path, args: &mut Arguments) {
    if target.is_dir() {
        args.paths("--tmpfs", &[target]);
        args.paths("--remount-ro", &[target]);
    } else {
        args.paths("--ro-bind", &[Path::new("/dev/null"), target]);
    }
}

/// bwrap refuses to mount onto a link, so the place it leads to is bound.
fn mount_target(path: &Path) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }
    if path.is_symlink() {
        return canonical_existing_path(path).ok();
    }
    Some(path.to_owned())
}
