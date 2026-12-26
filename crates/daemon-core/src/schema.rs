use fl_base::paths::DAEMON_NAME;
use fl_proto::check::{ensure, len, some};
use fl_proto::{Issue, Validate, parsed, str_enum};
use fl_proto_services::computers::ComputerErrorCode;
use fl_proto_services::server::ProjectLocation;
use serde::{Deserialize, Serialize};

use crate::problem::ProblemCode;

str_enum!(
    /// How long a runtime lives without anyone attached.
    Retention {
        /// While someone is attached.
        Clients = "clients",
        /// Until it is closed.
        Always = "always",
    }
);

str_enum!(
    /// What the runtime of a workspace is doing.
    WorkspaceState {
        Stopped = "stopped",
        Starting = "starting",
        Running = "running",
        Locked = "locked",
    }
);

/// What a client sees of a workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceInfo {
    pub id: String,
    pub cwd: String,
    pub projectless: bool,
    /// The home of Lines.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lines: bool,
    /// The linked server or the id of the computer that owns the folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<ProjectLocation>,
    pub state: WorkspaceState,
    /// Open event streams and sockets.
    pub clients: usize,
    /// Cursor of the newest message of the workspace.
    pub cursor: u64,
    /// Cursor just before the first message of the current runtime start.
    pub boot_cursor: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
}

/// A request to open a folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenWorkspace {
    pub cwd: String,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub projectless: Option<bool>,
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub location: Option<ProjectLocation>,
}

/// What a daemon can do beyond the first version of the protocol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Capabilities {
    pub transports: Vec<String>,
    pub resume: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restart: Option<bool>,
}

/// Sizes that a client has to respect or expect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub max_command_bytes: u64,
    pub replay_entries: u64,
    pub replay_chars: u64,
}

/// Who answers at the address of a daemon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaemonHello {
    pub name: String,
    pub version: String,
    pub protocol_version: u32,
    pub epoch: String,
    pub pid: u32,
    pub started_at: String,
    pub owned: bool,
    pub retain: Retention,
    pub capabilities: Capabilities,
    pub limits: Limits,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceReply {
    pub workspace: WorkspaceInfo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceList {
    pub workspaces: Vec<WorkspaceInfo>,
}

/// Problem details of a refused request; `code` is the stable part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub status: u16,
    pub code: ProblemCode,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ComputerErrorCode>,
}

impl Validate for WorkspaceInfo {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(!self.id.is_empty(), path, "id", "must not be empty")?;
        ensure(!self.cwd.is_empty(), path, "cwd", "must not be empty")?;
        ensure(self.pid != Some(0), path, "pid", "must be positive")
    }
}

impl Validate for OpenWorkspace {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.cwd, 1, 4096, path, "cwd")
    }
}

impl Validate for DaemonHello {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(
            self.name == DAEMON_NAME,
            path,
            "name",
            "is not a daemon of Flecten",
        )?;
        ensure(
            self.protocol_version > 0,
            path,
            "protocolVersion",
            "must be positive",
        )?;
        ensure(!self.epoch.is_empty(), path, "epoch", "must not be empty")
    }
}

impl Validate for WorkspaceReply {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.workspace
            .validate(&fl_proto::check::join(path, "workspace"))
    }
}

impl Validate for WorkspaceList {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.workspaces
            .validate(&fl_proto::check::join(path, "workspaces"))
    }
}

impl Validate for Problem {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

parsed!(
    OpenWorkspace,
    DaemonHello,
    WorkspaceReply,
    WorkspaceList,
    Problem
);
