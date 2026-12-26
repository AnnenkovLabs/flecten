//! Flecten's own source, which a line reads to give directions: `source/` beside the packaged
//! agent, the repository in development.

use std::path::{Path, PathBuf};

/// The source for the agent at `executable`, if this install has one.
pub fn flecten_source_from(executable: &Path) -> Option<PathBuf> {
    let beside = executable.parent()?;
    // The second is the repository of an agent built into `dist/`.
    let mut roots = vec![beside.join("source")];
    roots.extend(beside.parent().map(Path::to_owned));
    if cfg!(debug_assertions) {
        roots.push(fl_base::paths::resolve(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        ));
    }
    roots
        .into_iter()
        .find(|root| root.join("ui/src/lib").exists())
}

/// The source for this process.
pub fn flecten_source() -> Option<PathBuf> {
    flecten_source_from(&std::env::current_exe().ok()?)
}
