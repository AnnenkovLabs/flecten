use std::path::Path;
use std::sync::Arc;

use fl_base::paths::canonical_path;
use fl_base::{Error, Result};
use fl_config::CONFIG_FILE;
use fl_daemon_core::Workspace;
use fl_ports::OnDrop;
use fl_proto_services::lines::{LINES_HOME_DIR, LinesSettings};
use serde_json::Value;

/// What the observer needs of a folder.
#[derive(Clone)]
pub enum Observed {
    /// A workspace of this daemon.
    Local(Arc<Workspace>),
    /// A folder of a linked computer.
    Linked { id: String, cwd: String },
}

impl Observed {
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Local(workspace) => workspace.id(),
            Self::Linked { id, .. } => id,
        }
    }

    pub(crate) fn cwd(&self) -> &str {
        match self {
            Self::Local(workspace) => workspace.cwd(),
            Self::Linked { cwd, .. } => cwd,
        }
    }

    pub(crate) fn retain_task(&self) -> OnDrop {
        match self {
            Self::Local(workspace) => workspace.retain_task(),
            Self::Linked { .. } => OnDrop::none(),
        }
    }

    pub(super) fn is(&self, home: &Arc<Workspace>) -> bool {
        matches!(self, Self::Local(workspace) if Arc::ptr_eq(workspace, home))
    }
}

/// The folder of the home of Lines, or nothing when the settings turn Lines off.
pub fn lines_home(profile: &Path, config: Option<&Path>) -> Result<Option<String>> {
    let config = config.map_or_else(|| profile.join(CONFIG_FILE), Path::to_owned);
    if let Some(bytes) = fl_base::fs::read_optional(&config, 64 * 1024 * 1024)? {
        let value: Value = fl_base::json::parse(&String::from_utf8_lossy(&bytes))?;
        if let Some(lines) = value.get("lines") {
            let settings: LinesSettings = fl_base::json::from_value(lines.clone())
                .map_err(|error| Error::invalid(format!("lines settings: {error}")))?;
            if !settings.enabled {
                return Ok(None);
            }
        }
    }
    let home = canonical_path(&profile.join(LINES_HOME_DIR))?;
    Ok(Some(home.to_string_lossy().into_owned()))
}
