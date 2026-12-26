//! Contract of server mode: a headless daemon on a VPS, and the link a computer opens to it.

use fl_proto::check::{len, url};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::formats::hex_id;

/// The id of an added computer: `pc_` and 16 hex digits.
pub fn computer_id(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    hex_id(text, "pc_", path, key)
}

/// Where a project lives. Local projects reach the server only through the link.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum ProjectLocation {
    Local,
    Server,
    Computer(String),
}

impl TryFrom<String> for ProjectLocation {
    type Error = Issue;
    fn try_from(text: String) -> Result<Self, Issue> {
        match text.as_str() {
            "local" => Ok(Self::Local),
            "server" => Ok(Self::Server),
            _ => computer_id(&text, "", "").map(|()| Self::Computer(text)),
        }
    }
}

impl From<ProjectLocation> for String {
    fn from(location: ProjectLocation) -> String {
        match location {
            ProjectLocation::Local => "local".to_owned(),
            ProjectLocation::Server => "server".to_owned(),
            ProjectLocation::Computer(id) => id,
        }
    }
}

/// A local project the person shared with the server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedProject {
    pub path: String,
    pub name: String,
}

/// A computer linked to the server. The computer dials out; nothing on it is exposed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerComputer {
    pub id: String,
    pub name: String,
    pub online: bool,
    pub last_seen_at: String,
    /// Only these can be reached.
    pub projects: Vec<SharedProject>,
}

str_enum!(
    /// Why `link.connect` failed, for the window to translate.
    LinkErrorCode {
        BadAddress = "bad_address", Unreachable = "unreachable", Tls = "tls",
        BadCode = "bad_code", Version = "version", Refused = "refused",
    }
);
str_enum!(LinkStatus {
    None = "none", Connecting = "connecting", Online = "online", Offline = "offline",
    Refused = "refused",
});

/// What the desktop knows about its server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerLinkState {
    pub status: LinkStatus,
    #[serde(deserialize_with = "Option::deserialize")]
    pub url: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub server_name: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub server_version: Option<String>,
    /// Local projects shared with the server.
    pub shared: Vec<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub error: Option<String>,
}

/// A repository cloned on the server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerProject {
    pub path: String,
    pub name: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub remote: Option<String>,
}

/// What the server knows about itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerState {
    pub name: String,
    pub version: String,
    pub url: String,
    pub computers: Vec<ServerComputer>,
    pub projects: Vec<ServerProject>,
    /// Providers that have credentials on the server.
    pub providers: Vec<String>,
    /// When Lines state was moved from a computer.
    #[serde(deserialize_with = "Option::deserialize")]
    pub migrated_at: Option<String>,
}

str_enum!(LinkDevice { Desktop = "desktop" });

/// Messages on the link WebSocket, both ways, one JSON object per frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum LinkFrame {
    /// Computer to server, first frame.
    Hello {
        #[serde(rename = "computerId")]
        computer_id: String,
        name: String,
        version: String,
        shared: Vec<SharedProject>,
    },
    /// Server to computer: run one daemon command in a shared project.
    Call {
        id: String,
        project: String,
        command: Map<String, Value>,
    },
    /// Computer to server: the answer to a call.
    Result {
        id: String,
        ok: bool,
        #[serde(
            default,
            deserialize_with = "fl_proto::check::some",
            skip_serializing_if = "Option::is_none"
        )]
        value: Option<Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Computer to server: a relayed message of a session in a shared project.
    Event {
        project: String,
        message: Map<String, Value>,
    },
    /// Computer to server: the person was active on this computer.
    Activity {
        at: String,
        device: LinkDevice,
    },
    /// Computer to server: the shared project list changed.
    Shared {
        projects: Vec<SharedProject>,
    },
    /// Window to server through the computer, answered with `result`.
    Forward {
        id: String,
        command: Map<String, Value>,
    },
    /// Server to computer: a message for the desktop window.
    Push {
        workspace: String,
        message: Map<String, Value>,
    },
    Ping,
    Pong,
}

/// Daemon commands the server may send over the link. The computer refuses anything else.
pub const LINK_CALLS: [&str; 13] = [
    "run",
    "steer",
    "stop",
    "status",
    "sessions.list",
    "sessions.get",
    "sandboxes.create",
    "sandboxes.list",
    "sandboxes.apply",
    "approval.respond",
    "question.respond",
    "atlas.unfinished",
    "events.replay",
];

impl Validate for ServerComputer {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, 64, path, "id")?;
        len(&self.name, 1, 80, path, "name")
    }
}

impl Validate for ServerLinkState {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.url
            .as_mut()
            .map_or(Ok(()), |text| url(text, path, "url").map(drop))
    }
}

impl Validate for ServerState {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        url(&mut self.url, path, "url")?;
        self.computers
            .validate(&fl_proto::check::join(path, "computers"))
    }
}

impl Validate for LinkFrame {
    fn validate(&mut self, _: &str) -> Result<(), Issue> {
        Ok(())
    }
}

parsed!(ServerComputer, ServerLinkState, ServerState, LinkFrame);

/// The commands about the linked server, which only the daemon of a computer can answer.
pub const SERVER_COMMANDS: [&str; 9] = [
    "link.connect",
    "link.disconnect",
    "link.migrate",
    "link.share",
    "link.state",
    "server.clone",
    "server.providers.copy",
    "server.remove",
    "server.state",
];
