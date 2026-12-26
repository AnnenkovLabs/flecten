//! Paths of tool arguments.

use std::path::{Path, PathBuf};

use fl_base::paths::resolve_from;
use fl_ports::expand_home;

/// The file an argument names, as the tools find it: from `cwd`, with `~` as the home folder.
pub(crate) fn absolute(cwd: &Path, path: &str) -> PathBuf {
    resolve_from(cwd, &expand_home(path))
}

pub(crate) fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
