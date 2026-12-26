//! Where things are: canonical paths, the state of a project, and the records of a profile.

mod canonical;
mod daemon_record;
mod inside;
mod project_index;
mod state;
mod update_settings;

pub use canonical::{
    canonical_existing_path, canonical_path, real_path, relative_posix, resolve, resolve_from,
};
pub use daemon_record::*;
pub use inside::{below, canonical_or_resolved, display_path, is_inside};
pub use project_index::*;
pub use state::{
    ProjectPaths, SessionPaths, home_dir, project_paths, prompts_override, resolve_state_root,
    scratch_root, session_paths, temp_dir,
};
pub use update_settings::{GithubRepo, UpdateChannel, UpdateSettings, is_github_name};
