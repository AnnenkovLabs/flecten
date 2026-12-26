//! Whether the user trusts a project. The answer belongs to the real folder and survives a restart.

use std::path::{Path, PathBuf};

use fl_base::paths::{
    ProjectTrust, canonical_project_path, read_project_index, same_project_path, set_project_trust,
};
use fl_base::strings::trim;
use fl_base::{Result, env};
use fl_config::config_path;

/// The folder with the settings and the list of projects.
fn profile_folder(cwd: &Path) -> PathBuf {
    let named = env::product("PROFILE").filter(|path| !trim(path).is_empty());
    named.map_or_else(
        || {
            let config = config_path(cwd, None);
            config.parent().map_or_else(PathBuf::new, Path::to_owned)
        },
        |path| PathBuf::from(trim(&path)),
    )
}

/// The trust of the project in `root`. Without a project nothing foreign is loaded, so that is
/// trusted.
pub fn project_trust(cwd: &Path, root: Option<&Path>) -> Result<ProjectTrust> {
    let Some(root) = root else {
        return Ok(ProjectTrust::Trusted);
    };
    let index = read_project_index(&profile_folder(cwd))?;
    let path = canonical_project_path(root)?;
    let known = index
        .projects
        .iter()
        .find(|project| same_project_path(&project.path, &path));
    Ok(known.map(|project| project.trust).unwrap_or_default())
}

/// Remembers the decision of the user.
pub fn save_project_trust(cwd: &Path, root: &Path, trust: ProjectTrust) -> Result<()> {
    set_project_trust(&profile_folder(cwd), root, trust).map(drop)
}
