use std::path::{Component, Path, PathBuf};

use super::{canonical_path, resolve};

/// The real path, or the absolute one when it cannot be read.
pub fn canonical_or_resolved(path: &Path) -> PathBuf {
    canonical_path(path).unwrap_or_else(|_| resolve(path))
}

fn same_part(left: Component<'_>, right: Component<'_>) -> bool {
    if cfg!(windows) {
        left.as_os_str().to_string_lossy().to_lowercase()
            == right.as_os_str().to_string_lossy().to_lowercase()
    } else {
        left == right
    }
}

/// `path` below `root`, both already resolved.
pub fn below(root: &Path, path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    for expected in root.components() {
        if !same_part(expected, parts.next()?) {
            return None;
        }
    }
    Some(parts.as_path().to_path_buf())
}

/// Whether `path` is in `cwd` or in one of the open folders, by its name or by its real path.
pub fn is_inside(cwd: &Path, path: &Path, external_paths: &[PathBuf]) -> bool {
    let resolved = resolve(path);
    let canonical = canonical_or_resolved(&resolved);
    std::iter::once(cwd)
        .chain(external_paths.iter().map(PathBuf::as_path))
        .any(|root| {
            let root = resolve(root);
            let real = canonical_or_resolved(&root);
            [&root, &real]
                .iter()
                .any(|root| below(root, &resolved).is_some() || below(root, &canonical).is_some())
        })
}

/// The path as the model sees it: relative with `/` inside the project, else unchanged.
pub fn display_path(cwd: &Path, path: &Path) -> String {
    let unchanged = || path.to_string_lossy().into_owned();
    if !is_inside(cwd, path, &[]) {
        return unchanged();
    }
    let resolved = resolve(path);
    let root = resolve(cwd);
    let relative = below(&root, &resolved).or_else(|| {
        let real_root = canonical_or_resolved(&root);
        below(&real_root, &resolved)
            .or_else(|| below(&real_root, &canonical_or_resolved(&resolved)))
    });
    match relative {
        Some(rel) if rel.as_os_str().is_empty() => ".".into(),
        Some(rel) => {
            let parts: Vec<_> = rel.iter().map(|part| part.to_string_lossy()).collect();
            parts.join("/")
        }
        None => unchanged(),
    }
}
