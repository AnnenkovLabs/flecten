use std::path::{Path, PathBuf};

use super::{canonical_path, resolve};
use crate::{Result, env};

/// The state folder of a project: `FLECTEN_STATE_DIR`, or `.flecten` in the project.
pub fn resolve_state_root(project: &Path) -> PathBuf {
    state_override().unwrap_or_else(|| project.join(".flecten"))
}

/// The folder for files that the agent makes for itself.
pub fn scratch_root(project: &Path) -> PathBuf {
    match state_override() {
        Some(state) => state.join("scratch"),
        None => project.join(".flecten-scratch"),
    }
}

fn state_override() -> Option<PathBuf> {
    env::text("FLECTEN_STATE_DIR").map(|path| resolve(Path::new(&path)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectPaths {
    /// The state folder itself.
    pub flecten: PathBuf,
    pub db: PathBuf,
    pub profile: PathBuf,
    pub terms: PathBuf,
    /// Held by the one core that works in the project.
    pub lock: PathBuf,
}

pub fn project_paths(project: &Path) -> ProjectPaths {
    let flecten = resolve_state_root(project);
    ProjectPaths {
        db: flecten.join("flecten.db"),
        profile: flecten.join("profile.json"),
        terms: flecten.join("terms.jsonl"),
        lock: flecten.join("sidecar.lock"),
        flecten,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionPaths {
    /// The real path of the project.
    pub root: PathBuf,
    pub session: PathBuf,
    pub spec: PathBuf,
    pub pages: PathBuf,
    pub events: PathBuf,
    pub logs: PathBuf,
    pub queue: PathBuf,
    pub attachments: PathBuf,
}

pub fn session_paths(project: &Path, session_id: &str) -> Result<SessionPaths> {
    let root = canonical_path(project)?;
    let session = resolve_state_root(&root).join("sessions").join(session_id);
    Ok(SessionPaths {
        spec: session.join("spec.json"),
        pages: session.join("pages"),
        events: session.join("events.jsonl"),
        logs: session.join("logs"),
        queue: session.join("queue.json"),
        attachments: session.join("attachments"),
        root,
        session,
    })
}

/// The user's home folder; the root of the filesystem when the system does not tell.
pub fn home_dir() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| PathBuf::from(std::path::MAIN_SEPARATOR_STR))
}

/// The folder of the system for temporary files. It can be small or in memory.
pub fn temp_dir() -> PathBuf {
    let named = ["TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(|name| env::text(name));
    match named.filter(|_| cfg!(unix)) {
        Some(path) => PathBuf::from(path).components().collect(),
        None => std::env::temp_dir(),
    }
}

/// A folder with prompts of the user, from `FLECTEN_PROMPTS_DIR`.
pub fn prompts_override() -> Option<PathBuf> {
    let path = env::product("PROMPTS_DIR")?;
    let path = path.trim();
    (!path.is_empty()).then(|| PathBuf::from(path))
}
