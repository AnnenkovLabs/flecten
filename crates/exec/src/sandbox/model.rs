//! What a manager of sandboxes takes and gives.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Serialize, Serializer};
use serde_json::json;

use super::ports::PORT_BLOCK;
use super::registry::{SandboxOwner, SandboxRecord};
use super::status::WorktreeStatus;

/// Where the sandboxes of a project live.
#[derive(Clone, Default)]
pub struct SandboxManagerOptions {
    /// Folder of the project; its state folder keeps the records.
    pub project: PathBuf,
    /// Folder for worktrees; one per repository below the home folder of the user when absent.
    pub root: Option<PathBuf>,
    /// Folder of the port leases, shared by every project of the user.
    pub ports: Option<PathBuf>,
    /// Setup commands of a project run only while this says that it is trusted.
    pub trusted: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

/// A sandbox to make.
#[derive(Debug, Clone)]
pub struct NewSandbox {
    pub owner: SandboxOwner,
    /// The commit the checkout is on when absent.
    pub base: Option<String>,
    pub id: Option<String>,
    /// A branch of the caller's choice instead of `flecten/<id>`.
    pub branch: Option<String>,
    /// Removal leaves the branch.
    pub keep_branch: bool,
    /// `-c` settings of git for the checkout.
    pub config: Vec<String>,
}

impl NewSandbox {
    /// A sandbox from the current commit on a new branch.
    pub fn new(owner: SandboxOwner) -> Self {
        Self {
            owner,
            base: None,
            id: None,
            branch: None,
            keep_branch: false,
            config: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SandboxCreated {
    #[serde(flatten)]
    pub record: SandboxRecord,
    /// Files copied from the checkout by the include list.
    pub copied: usize,
}

/// A sandbox as lists show it. `applied` holds only while nothing was committed since then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SandboxView {
    #[serde(flatten)]
    pub record: SandboxRecord,
    /// Absent when the folder is gone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<WorktreeStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxFinish {
    /// It had changed nothing and is gone.
    Removed,
    Kept {
        record: Box<SandboxRecord>,
        status: WorktreeStatus,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxApply {
    Applied {
        files: u64,
    },
    NoChanges,
    /// Nothing was changed; `detail` is what git said.
    Conflict {
        detail: String,
    },
}

/// The form clients read: `applied` tells which of the other fields are there.
impl Serialize for SandboxApply {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Applied { files } => json!({ "applied": true, "files": files }),
            Self::NoChanges => json!({ "applied": false, "reason": "no_changes" }),
            Self::Conflict { detail } => {
                json!({ "applied": false, "reason": "conflict", "detail": detail })
            }
        }
        .serialize(serializer)
    }
}

/// What a command started for a sandbox finds in its environment.
pub fn sandbox_environment(record: &SandboxRecord) -> BTreeMap<String, String> {
    [
        ("FLECTEN_SANDBOX", record.id.clone()),
        ("FLECTEN_SANDBOX_PATH", record.path.clone()),
        ("FLECTEN_ROOT_PATH", record.repo.clone()),
        ("FLECTEN_PORT", record.port.to_string()),
        ("FLECTEN_PORT_COUNT", PORT_BLOCK.to_string()),
        ("PORT", record.port.to_string()),
    ]
    .map(|(name, value)| (name.to_owned(), value))
    .into()
}
