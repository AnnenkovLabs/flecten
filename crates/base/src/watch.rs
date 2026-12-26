use std::path::{Path, PathBuf};

use notify::event::CreateKind;
use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

/// Follows a path until it is dropped.
pub struct Watcher(#[allow(dead_code)] RecommendedWatcher);

/// Reports changes at `path`, or gives nothing where the system cannot: the path is gone, or other
/// programs took every file watch there is. Nothing may stop working over a missing watch.
///
/// `on_change` gets the name below `path` with `/` between its parts, the file's own name when
/// `path` is a file, or nothing when the system lost track and anything may have changed. It is
/// called from a thread of the watcher.
pub fn watch_path(
    path: &Path,
    recursive: bool,
    on_change: Box<dyn Fn(Option<String>) + Send>,
) -> Option<Watcher> {
    let root = crate::paths::canonical_existing_path(path).ok()?;
    let mode = if recursive {
        RecursiveMode::Recursive
    } else {
        RecursiveMode::NonRecursive
    };
    let base = if root.is_dir() {
        root.clone()
    } else {
        root.parent()?.to_owned()
    };
    let config = Config::default().with_follow_symlinks(false);
    let report = move |event: notify::Result<notify::Event>| match event {
        Ok(event) if matches!(event.kind, EventKind::Access(_)) => {}
        Ok(event) if event.need_rescan() => on_change(None),
        Ok(event) => {
            let folder = recursive && event.kind == EventKind::Create(CreateKind::Folder);
            for path in &event.paths {
                on_change(name(&base, path));
                // What came into the folder before the system followed it is in no event.
                let mut inside = if folder { entries(path) } else { Vec::new() };
                while let Some(path) = inside.pop() {
                    on_change(name(&base, &path));
                    if path.is_dir() && !path.is_symlink() {
                        inside.extend(entries(&path));
                    }
                }
            }
        }
        Err(_) => on_change(None),
    };
    let mut watcher = RecommendedWatcher::new(report, config).ok()?;
    watcher.watch(&root, mode).ok()?;
    Some(Watcher(watcher))
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

fn name(base: &Path, path: &Path) -> Option<String> {
    crate::paths::relative_posix(base, path).filter(|name| !name.is_empty())
}
