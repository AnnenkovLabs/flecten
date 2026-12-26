//! The IDE terminal: tabs, the output stream and its commands.

use serde::{Deserialize, Serialize};

use crate::check::{join, len, opt_len, range};
use crate::{Issue, Validate, parsed, str_enum};

str_enum!(TerminalOwner { User = "user", Agent = "agent" });
str_enum!(TerminalRole { Talker = "talker", Worker = "worker" });

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalProfile {
    pub id: String,
    pub label: String,
    pub shell: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalTabInfo {
    pub id: String,
    pub pty_id: String,
    pub owner: TerminalOwner,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<TerminalRole>,
    pub title: String,
    pub shell: String,
    pub shell_name: String,
    pub cwd: String,
    pub cols: u32,
    pub rows: u32,
    pub running: bool,
    pub exit_code: Option<i64>,
    pub signal: Option<String>,
    pub created_at: i64,
    pub last_activity_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_by_agent: Option<bool>,
    /// Only in the reply to `list`: a program holds the terminal. Absent when it cannot be told.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busy: Option<bool>,
}

/// The `terminal.*` events.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TerminalStreamEvent {
    #[serde(rename = "terminal.tabs")]
    Tabs {
        tabs: Vec<TerminalTabInfo>,
        profiles: Vec<TerminalProfile>,
    },
    #[serde(rename = "terminal.data")]
    Data {
        id: String,
        data: String,
        cursor: u64,
    },
    #[serde(rename = "terminal.exit", rename_all = "camelCase")]
    Exit {
        id: String,
        exit_code: Option<i64>,
        signal: Option<String>,
    },
    #[serde(rename = "terminal.error")]
    Error { id: String, message: String },
}

str_enum!(IdeTerminalAction {
    List = "list", Create = "create", Read = "read", Write = "write", Run = "run",
    Resize = "resize", Rename = "rename", Restart = "restart", Stop = "stop", Close = "close",
});

fn default_cols() -> u32 {
    100
}

fn default_rows() -> u32 {
    24
}

/// Input of the `ide.terminal` command, without its `type` and `requestId`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdeTerminalInput {
    pub action: IdeTerminalAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(default)]
    pub cursor: u64,
    #[serde(default = "default_cols")]
    pub cols: u32,
    #[serde(default = "default_rows")]
    pub rows: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_reply: Option<bool>,
    /// `create`: an agent opens the tab and may later `run` a line in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdeTerminalResponse {
    pub data: String,
    pub cursor: u64,
    pub epoch: i64,
    pub reset: bool,
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab: Option<TerminalTabInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tabs: Option<Vec<TerminalTabInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profiles: Option<Vec<TerminalProfile>>,
}

impl Validate for TerminalProfile {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        len(&self.label, 1, usize::MAX, path, "label")?;
        len(&self.shell, 1, usize::MAX, path, "shell")
    }
}

impl Validate for TerminalTabInfo {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.id, 1, usize::MAX, path, "id")?;
        len(&self.pty_id, 1, usize::MAX, path, "ptyId")?;
        range(f64::from(self.cols), 1.0, f64::MAX, path, "cols")?;
        range(f64::from(self.rows), 1.0, f64::MAX, path, "rows")?;
        range(self.created_at as f64, 0.0, f64::MAX, path, "createdAt")?;
        range(
            self.last_activity_at as f64,
            0.0,
            f64::MAX,
            path,
            "lastActivityAt",
        )
    }
}

impl Validate for TerminalStreamEvent {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        match self {
            Self::Tabs { tabs, profiles } => {
                tabs.validate(&join(path, "tabs"))?;
                profiles.validate(&join(path, "profiles"))
            }
            Self::Data { id, .. } | Self::Exit { id, .. } | Self::Error { id, .. } => {
                len(id, 1, usize::MAX, path, "id")
            }
        }
    }
}

impl Validate for IdeTerminalInput {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        opt_len(&self.id, 1, 200, path, "id")?;
        opt_len(&self.shell, 1, 500, path, "shell")?;
        opt_len(&self.cwd, 1, 1000, path, "cwd")?;
        opt_len(&self.title, 0, 120, path, "title")?;
        opt_len(&self.data, 0, 65536, path, "data")?;
        range(f64::from(self.cols), 10.0, 500.0, path, "cols")?;
        range(f64::from(self.rows), 2.0, 200.0, path, "rows")
    }
}

impl Validate for IdeTerminalResponse {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.tab.validate(&join(path, "tab"))?;
        self.tabs.validate(&join(path, "tabs"))?;
        self.profiles.validate(&join(path, "profiles"))
    }
}

parsed!(
    TerminalProfile,
    TerminalTabInfo,
    TerminalStreamEvent,
    IdeTerminalInput,
    IdeTerminalResponse
);
