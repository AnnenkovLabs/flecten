//! Contract of working with several computers: the daemon keeps a connection to every added one,
//! opens their folders as its own workspaces and tells the window what happens there.

use fl_proto::check::{count, ensure, join, len, number, range, some, url};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::server::{LinkErrorCode, computer_id};

str_enum!(
    /// Why adding or reaching a computer failed, for the window to translate.
    ComputerErrorCode {
        BadAddress = "bad_address", Unreachable = "unreachable", Tls = "tls",
        BadCode = "bad_code", Version = "version", Refused = "refused",
        /// The address leads back to this computer.
        SelfAddress = "self",
        /// This computer is already in the list.
        Known = "known",
        SshClient = "ssh_client", SshUnreachable = "ssh_unreachable",
        /// The host asks for a password or refused the key: only keys and the agent are used.
        SshLogin = "ssh_login",
        SshHostKey = "ssh_host_key",
        /// Signed in, but the product is not on that computer yet.
        SshMissing = "ssh_missing",
        SshUnsupported = "ssh_unsupported", SshInstall = "ssh_install", SshStart = "ssh_start",
    }
);

impl From<LinkErrorCode> for ComputerErrorCode {
    fn from(code: LinkErrorCode) -> Self {
        match code {
            LinkErrorCode::BadAddress => Self::BadAddress,
            LinkErrorCode::Unreachable => Self::Unreachable,
            LinkErrorCode::Tls => Self::Tls,
            LinkErrorCode::BadCode => Self::BadCode,
            LinkErrorCode::Version => Self::Version,
            LinkErrorCode::Refused => Self::Refused,
        }
    }
}

str_enum!(
    /// `outdated`: it answers, but its version is too old. `refused`: it removed this computer.
    ComputerStatus {
        Connecting = "connecting", Online = "online", Offline = "offline",
        Refused = "refused", Outdated = "outdated",
    }
);

/// What a computer can do for another one. Checked by name, never by version.
pub const COMPUTER_FEATURES: [&str; 4] = ["move", "ports", "load", "chats"];

str_enum!(ComputerRouteKind {
    Local = "local", Lan = "lan", Tailscale = "tailscale", Ssh = "ssh", Internet = "internet",
});
str_enum!(ComputerLinkKind { Link = "link", Ssh = "ssh" });
str_enum!(ComputerStep {
    Connecting = "connecting", Checking = "checking", Installing = "installing",
    Starting = "starting", Pairing = "pairing",
});

/// One way to reach a computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputerRoute {
    pub kind: ComputerRouteKind,
    /// Host, or the SSH destination. Shown, never parsed.
    pub address: String,
    pub secure: bool,
    /// In use right now.
    pub active: bool,
    /// The computer told it by itself; the first one came from the person.
    pub learned: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputerLoad {
    pub cores: u64,
    /// Busy share of all cores, 0 to 1.
    #[serde(serialize_with = "number")]
    pub cpu: f64,
    /// Free share of the memory, 0 to 1.
    #[serde(serialize_with = "number")]
    pub memory: f64,
    /// Agents at work there.
    pub running: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Computer {
    pub id: String,
    /// The person's name for it, or the name it gave itself.
    pub name: String,
    pub route: ComputerLinkKind,
    pub address: String,
    /// False when traffic travels over plain http in a local network.
    pub secure: bool,
    pub status: ComputerStatus,
    #[serde(deserialize_with = "Option::deserialize")]
    pub error: Option<ComputerErrorCode>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub version: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub platform: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub latency_ms: Option<u64>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub last_seen_at: Option<String>,
    /// What it can do beyond folders and chats; empty for an older one.
    pub features: Vec<String>,
    /// Every known way to it, the best one first.
    pub routes: Vec<ComputerRoute>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub load: Option<ComputerLoad>,
    /// Connected models there as `provider/model`; null when it never told them.
    #[serde(deserialize_with = "Option::deserialize")]
    pub models: Option<Vec<String>>,
    /// It is off or asleep and can be woken over the local network.
    pub wakeable: bool,
    /// Grows whenever the folders `computers.projects` answers for it change.
    pub revision: u64,
    /// The same for what runs there.
    pub activity_revision: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputerSelf {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub load: Option<ComputerLoad>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputersState {
    #[serde(rename = "self")]
    pub this: ComputerSelf,
    pub computers: Vec<Computer>,
}

/// What a chat over there is doing right now. A chat that does nothing is not listed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerActivity {
    pub cwd: String,
    pub session_id: String,
    pub running: bool,
    pub approvals: u64,
    pub questions: u64,
}

str_enum!(ProjectTrustMark { Unknown = "unknown", Trusted = "trusted", Untrusted = "untrusted" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputerSession {
    pub id: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A folder of another computer, in the shape `projects.list` answers. Unknown keys are kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerProject {
    pub path: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub project_root: Option<String>,
    pub name: String,
    pub trust: ProjectTrustMark,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_opened_at: Option<String>,
    /// `host/owner/name` of its git origin: equal for the same repository on two computers.
    #[serde(
        default,
        deserialize_with = "some",
        skip_serializing_if = "Option::is_none"
    )]
    pub repository: Option<Option<String>>,
    pub sessions: Vec<ComputerSession>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerProjects {
    pub id: String,
    pub revision: u64,
    pub activity_revision: u64,
    pub projects: Vec<ComputerProject>,
    pub activity: Vec<ComputerActivity>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputerFolder {
    pub name: String,
    pub path: String,
    pub repository: bool,
}

/// Folders inside one folder of another computer, for choosing a project there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputerFolders {
    pub path: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub parent: Option<String>,
    pub folders: Vec<ComputerFolder>,
}

/// Messages of `GET /api/computer`, one JSON object per frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ComputerFrame {
    Hello {
        name: String,
        version: String,
        platform: String,
        epoch: String,
        #[serde(default)]
        features: Vec<String>,
        /// Addresses its listener answers at now, for other ways to it.
        #[serde(default)]
        addresses: Vec<String>,
        /// Hardware addresses of its network cards, to wake it.
        #[serde(default)]
        macs: Vec<String>,
    },
    Addresses {
        addresses: Vec<String>,
    },
    Load {
        load: ComputerLoad,
    },
    Models {
        models: Vec<String>,
    },
    Projects {
        projects: Vec<ComputerProject>,
    },
    Activity {
        activity: Vec<ComputerActivity>,
    },
    Ping,
    Pong,
}

fn addresses(list: &mut [String], path: &str) -> Result<(), Issue> {
    count(list.len(), 0, 16, path, "addresses")?;
    list.iter_mut()
        .try_for_each(|item| url(item, path, "addresses").map(drop))
}

impl Validate for ComputerLoad {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(self.cores > 0, path, "cores", "Expected a positive number")?;
        range(self.cpu, 0.0, 1.0, path, "cpu")?;
        range(self.memory, 0.0, 1.0, path, "memory")
    }
}

impl Validate for Computer {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        computer_id(&self.id, path, "id")?;
        len(&self.name, 1, 80, path, "name")?;
        self.load.validate(&join(path, "load"))
    }
}

impl Validate for ComputersState {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.this.load.validate(&join(path, "self.load"))?;
        self.computers.validate(&join(path, "computers"))
    }
}

impl Validate for ComputerProject {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

impl Validate for ComputerProjects {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        computer_id(&self.id, path, "id")
    }
}

impl Validate for ComputerFolders {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

impl Validate for ComputerFrame {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            ComputerFrame::Hello {
                addresses: list,
                macs,
                ..
            } => {
                count(macs.len(), 0, 8, path, "macs")?;
                addresses(list, path)
            }
            ComputerFrame::Addresses { addresses: list } => addresses(list, path),
            ComputerFrame::Load { load } => load.validate(&join(path, "load")),
            ComputerFrame::Models { models } => count(models.len(), 0, 5000, path, "models"),
            _ => Ok(()),
        }
    }
}

parsed!(
    Computer,
    ComputersState,
    ComputerProject,
    ComputerProjects,
    ComputerFolders,
    ComputerFrame
);
