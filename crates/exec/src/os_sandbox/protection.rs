//! Files that a command must not change or read, wherever it may write.

use std::fs;
use std::path::{Path, PathBuf};

use fl_base::paths::{canonical_existing_path, canonical_path, resolve_from};
use fl_ports::{
    DEFAULT_PROTECTED_READ_PREFIXES, DEFAULT_PROTECTED_WRITE_PREFIXES, OsSandbox, browser_folder,
    permission_path,
};

use super::{Arguments, is_inside, unique};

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
    let mut read_denied = vec![browser_folder()];
    read_denied.extend_from_slice(&policy.read_denied_paths);
    Protection {
        read_only: collect(&DEFAULT_PROTECTED_WRITE_PREFIXES, &policy.read_only_paths),
        read_denied: collect(&DEFAULT_PROTECTED_READ_PREFIXES, &read_denied),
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
