//! Refuses paths that no line may touch, whatever the rules say.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::Result;
use fl_base::paths::canonical_path;
use fl_events::approval::{
    PermissionAction, PermissionDecision, PermissionPolicy, PermissionRequest,
};
use fl_ports::{
    DEFAULT_PROTECTED_READ_PREFIXES, DEFAULT_PROTECTED_WRITE_PREFIXES, is_env_file, permission_path,
};

use crate::{CriticalPaths, Platform};

pub const CLOSED_NOTE: &str = "This location is always closed to Lines.";
pub const READ_ONLY_NOTE: &str = "System location: read only for Lines.";
pub const PROJECT_NOTE: &str = "Protected project file: read only for Lines.";

/// Roots of the projects a line can know of, read fresh and bounded.
pub type ProjectRoots = Arc<dyn Fn() -> Result<Vec<String>> + Send + Sync>;

/// Decides which paths a line may not touch: the critical places of this system, secret files by
/// name in every folder, and the protected files of every project the line can know of, which are
/// those the sandbox protects in the current workspace.
pub struct LinesRefusal {
    closed: Vec<PathBuf>,
    read_only: Vec<PathBuf>,
    writable: Vec<PathBuf>,
    projects: ProjectRoots,
}

impl LinesRefusal {
    pub fn new(paths: &CriticalPaths, projects: ProjectRoots) -> Self {
        Self {
            closed: places(&paths.closed),
            read_only: places(&paths.read_only),
            writable: places(&paths.writable),
            projects,
        }
    }

    /// A deny for a path that is off limits. Cheap enough to be asked for every file.
    pub fn refuse(&self, request: &PermissionRequest, path: &Path) -> Option<PermissionDecision> {
        let cwd = Path::new(&request.cwd);
        let absolute = permission_path(&path.to_string_lossy(), cwd);
        let plain = fold(&absolute);
        let why = match self.why(request.action, &plain) {
            Some(why) => why,
            // Links must not lead anywhere unseen.
            None => match canonical_path(&absolute) {
                Err(error) => format!("the path could not be verified. {error}"),
                Ok(real) => {
                    let real = fold(&permission_path(&real.to_string_lossy(), cwd));
                    self.why(request.action, &real).filter(|_| real != plain)?
                }
            },
        };
        Some(PermissionDecision {
            policy: PermissionPolicy::Deny,
            reason: format!("{} ({}): {why}", request.tool, request.action.as_str()),
            approval_id: None,
            review: false,
            human_only: false,
        })
    }

    fn why(&self, action: PermissionAction, target: &Path) -> Option<String> {
        if is_inside(&self.closed, target) {
            return Some(CLOSED_NOTE.into());
        }
        let writes = match action {
            PermissionAction::Read => false,
            PermissionAction::Write => true,
            _ => return None,
        };
        let has_secret_name = target.iter().any(|segment| {
            is_env_file(&segment.to_string_lossy())
                || DEFAULT_PROTECTED_READ_PREFIXES
                    .iter()
                    .any(|name| fold(Path::new(name)) == segment)
        });
        if has_secret_name {
            return Some(CLOSED_NOTE.into());
        }
        if writes && is_inside(&self.read_only, target) && !is_inside(&self.writable, target) {
            return Some(READ_ONLY_NOTE.into());
        }
        let projects = match (self.projects)() {
            Ok(projects) => projects,
            Err(error) => return Some(error.message.to_string()),
        };
        for project in projects {
            let root = fold(&permission_path(&project, Path::new("/")));
            let Some(rest) = target
                .strip_prefix(root)
                .ok()
                .filter(|rest| rest.iter().next().is_some())
            else {
                continue;
            };
            if is_protected(&DEFAULT_PROTECTED_READ_PREFIXES, rest) {
                return Some(CLOSED_NOTE.into());
            }
            if writes && is_protected(&DEFAULT_PROTECTED_WRITE_PREFIXES, rest) {
                return Some(PROJECT_NOTE.into());
            }
        }
        None
    }
}

/// `permission_path` folds Windows already; the volumes of macOS ignore case by default.
fn fold(path: &Path) -> PathBuf {
    if Platform::current() == Platform::MacOs {
        return PathBuf::from(path.to_string_lossy().to_lowercase());
    }
    path.to_owned()
}

/// Each place as it is named and as its links resolve. macOS and Windows refuse to resolve some of
/// them; the name still protects those.
fn places(paths: &[String]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let root = Path::new("/");
    let both = paths.iter().flat_map(|path| {
        let real = canonical_path(Path::new(path)).ok();
        let real = real.map(|real| permission_path(&real.to_string_lossy(), root));
        [Some(permission_path(path, root)), real]
    });
    both.flatten()
        .map(|path| fold(&path))
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

fn is_inside(places: &[PathBuf], target: &Path) -> bool {
    places.iter().any(|place| target.starts_with(place))
}

fn is_protected(prefixes: &[&str], rest: &Path) -> bool {
    let mut names = prefixes.iter().filter(|prefix| !prefix.starts_with('~'));
    names.any(|name| rest.starts_with(fold(Path::new(name))))
}
