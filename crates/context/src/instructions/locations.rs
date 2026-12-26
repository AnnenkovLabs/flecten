//! The places instructions are read from.

use std::path::{Path, PathBuf};

use fl_base::paths::{home_dir, resolve};

use super::{DEFAULT_NESTED_DEPTH, DEFAULT_NESTED_FILES};

/// Files to read per kind; `None` takes the default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstructionLocations {
    pub managed: Option<Vec<PathBuf>>,
    pub user: Option<Vec<PathBuf>>,
    pub project: Option<Vec<PathBuf>>,
    pub local: Option<Vec<PathBuf>>,
    /// Preload the files of subfolders.
    pub nested: Option<bool>,
    pub nested_max_depth: Option<usize>,
    pub nested_max_files: Option<usize>,
}

/// The files of `cwd` and its parents, parents first, only inside a git repository.
fn ancestor_project_files(cwd: &Path) -> Vec<PathBuf> {
    let start = resolve(cwd);
    let mut folders: Vec<&Path> = Vec::new();
    let mut found_git = false;
    for folder in start.ancestors().take(8) {
        folders.push(folder);
        if folder.join(".git").exists() {
            found_git = true;
            break;
        }
    }
    // Broad parent folders must never bleed in.
    if !found_git {
        folders.truncate(1);
    }
    folders
        .iter()
        .rev()
        .flat_map(|folder| [folder.join("AGENTS.md"), folder.join("CLAUDE.md")])
        .collect()
}

#[cfg(windows)]
fn managed_files() -> Vec<PathBuf> {
    let data = PathBuf::from(
        fl_base::env::text("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into()),
    );
    ["Liquid", "Flecten"]
        .map(|name| data.join(name).join("AGENTS.md"))
        .into()
}

#[cfg(target_os = "macos")]
fn managed_files() -> Vec<PathBuf> {
    [
        "/Library/Application Support/Liquid/AGENTS.md",
        "/etc/liquid/AGENTS.md",
        "/Library/Application Support/Flecten/AGENTS.md",
        "/etc/flecten/AGENTS.md",
    ]
    .map(PathBuf::from)
    .into()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn managed_files() -> Vec<PathBuf> {
    ["/etc/liquid/AGENTS.md", "/etc/flecten/AGENTS.md"]
        .map(PathBuf::from)
        .into()
}

/// The default places for a session in `cwd`; every field is set.
pub fn default_instruction_locations(cwd: &Path) -> InstructionLocations {
    let home = home_dir();
    InstructionLocations {
        managed: Some(managed_files()),
        user: Some(
            [".config/liquid", ".liquid", ".config/flecten", ".flecten"]
                .map(|folder| {
                    let mut path = home.clone();
                    path.extend(folder.split('/'));
                    path.join("AGENTS.md")
                })
                .into(),
        ),
        project: Some(ancestor_project_files(cwd)),
        local: Some(vec![
            cwd.join("AGENTS.local.md"),
            cwd.join("CLAUDE.local.md"),
        ]),
        nested: Some(false),
        nested_max_depth: Some(DEFAULT_NESTED_DEPTH),
        nested_max_files: Some(DEFAULT_NESTED_FILES),
    }
}
