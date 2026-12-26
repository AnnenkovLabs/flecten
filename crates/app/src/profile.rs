//! The folder of the user's profile.

use std::path::PathBuf;

use fl_base::env;

/// Folder below the profile for chats without a project.
pub const SCRATCH_DIR: &str = "projectless";

/// The profile folder this process runs under.
pub(crate) fn profile() -> Option<PathBuf> {
    let profile = env::product("PROFILE")?;
    let profile = profile.trim();
    (!profile.is_empty()).then(|| profile.into())
}
