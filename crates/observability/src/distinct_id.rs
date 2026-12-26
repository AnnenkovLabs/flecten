//! The anonymous identifier, shared by every core of a profile through one file.

use std::path::{Path, PathBuf};

use fl_base::env::product_from;
use fl_base::fs::write_atomic_sync;
use fl_base::hash::uuid;
use fl_base::json::stringify_pretty;
use fl_base::paths::project_paths;
use fl_base::time::now_iso;
use fl_base::{Result, utf16};
use serde_json::{Value, json};

use crate::Env;

/// `<profile>/telemetry-id.json`, else in the state folder of the project.
pub fn distinct_id_path(cwd: &Path, env: &Env) -> PathBuf {
    let profile = product_from("PROFILE", &|name| env(name));
    match profile.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(profile) => Path::new(profile).join("telemetry-id.json"),
        None => project_paths(cwd)
            .flecten
            .join("diagnostics")
            .join("telemetry-id.json"),
    }
}

/// The stored identifier; `None` for a missing or unreadable file.
pub fn read_distinct_id(cwd: &Path, env: &Env) -> Option<String> {
    let text = std::fs::read_to_string(distinct_id_path(cwd, env)).ok()?;
    let file: Value = fl_base::json::parse(&text).ok()?;
    if file.get("schemaVersion")?.as_f64()? != 1.0 || !file.get("createdAt")?.is_string() {
        return None;
    }
    let id = file.get("distinctId")?.as_str()?;
    (8..=128).contains(&utf16::len(id)).then(|| id.to_owned())
}

fn new_id() -> String {
    format!("anon_{}", uuid())
}

fn write(distinct_id: &str, cwd: &Path, env: &Env) -> Result<()> {
    let file = json!({ "schemaVersion": 1, "distinctId": distinct_id, "createdAt": now_iso() });
    let text = format!("{}\n", stringify_pretty(&file));
    write_atomic_sync(&distinct_id_path(cwd, env), text.as_bytes(), Some(0o600))
}

/// The stored identifier, or a new one that is stored when the disk allows.
pub fn load_or_create_distinct_id(cwd: &Path, env: &Env) -> String {
    read_distinct_id(cwd, env).unwrap_or_else(|| {
        let id = new_id();
        // Without a file the identifier lasts as long as the process.
        let _ = write(&id, cwd, env);
        id
    })
}

/// Stores a new identifier.
pub fn rotate_distinct_id(cwd: &Path, env: &Env) -> Result<()> {
    write(&new_id(), cwd, env)
}
