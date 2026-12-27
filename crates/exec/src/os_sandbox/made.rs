//! Protected places that a command made. Nothing can be mounted on a path that is not there, so the
//! confinement cannot keep a command from making it; it is named afterwards instead.

use std::path::{Path, PathBuf};

use fl_ports::{
    DEFAULT_PROTECTED_READ_PREFIXES, DEFAULT_PROTECTED_WRITE_PREFIXES, OsSandbox, permission_path,
};

use super::unique;

/// The protected places that were not there when the command started.
pub struct Unmade {
    workspace: PathBuf,
    paths: Vec<PathBuf>,
}

fn there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

impl Unmade {
    pub fn of(policy: &OsSandbox) -> Self {
        let roots = [&policy.workspace_root]
            .into_iter()
            .chain(&policy.writable_paths);
        let defaults = roots.flat_map(|root| {
            DEFAULT_PROTECTED_WRITE_PREFIXES
                .iter()
                .chain(&DEFAULT_PROTECTED_READ_PREFIXES)
                .map(move |name| permission_path(name, root))
        });
        let given = policy
            .read_only_paths
            .iter()
            .chain(&policy.read_denied_paths)
            .map(|path| permission_path(&path.to_string_lossy(), &policy.workspace_root));
        Self {
            workspace: policy.workspace_root.clone(),
            paths: unique(defaults.chain(given).filter(|path| !there(path))),
        }
    }

    /// What to say after the command; `None` when it made none of them.
    pub fn note(&self) -> Option<String> {
        let made: Vec<_> = self
            .paths
            .iter()
            .filter(|path| there(path))
            .map(|path| path.strip_prefix(&self.workspace).unwrap_or(path))
            .map(|path| path.display().to_string())
            .collect();
        (!made.is_empty()).then(|| {
            format!(
                "\n[Protected files that did not exist before are there now: {}. The sandbox cannot \
                 keep a command from creating them; they were left in place.]",
                made.join(", ")
            )
        })
    }
}
