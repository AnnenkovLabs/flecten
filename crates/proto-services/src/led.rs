//! What a runtime asks its daemon to lead chats on other computers: `POST /v1/computers/led`.

use fl_proto::Issue;
use fl_proto::Validate;
use fl_proto::check::{ensure, len, read};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::moves::{MoveFile, move_id};

/// A chat on another computer and who leads it, as `<profile>/computers/led.json` keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedEntry {
    pub computer: String,
    pub computer_name: String,
    /// Folder of the chat there.
    pub cwd: String,
    pub chat: String,
    pub title: String,
    pub model: String,
    pub leader: String,
    pub leader_cwd: String,
    pub projectless: bool,
    /// The commit of the code that travelled there; null when the chat got none from here.
    #[serde(deserialize_with = "Option::deserialize")]
    pub base: Option<String>,
    /// The last state heard from there.
    pub state: String,
    /// Not delivered yet because the computer was away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Ending>,
    /// The package id a folder was made there with, so a failed start takes it away again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<String>,
    /// The chat was there at least once, so its absence means it was deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<bool>,
}

/// How a led chat ends over there: it stops, or it goes with all that was made for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ending {
    Stop,
    Drop,
}

/// Which way a file of a package travels, seen from the leading computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Send,
    Fetch,
}

/// One request to the daemon, told apart by `op`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum LedRequest {
    Computers {
        leader_cwd: String,
    },
    Command {
        computer: String,
        cwd: String,
        command: Value,
    },
    Folder {
        computer: String,
        id: String,
        leader_cwd: String,
    },
    Transfer {
        computer: String,
        id: String,
        direction: Direction,
        file: MoveFile,
    },
    /// Removes a package on both computers.
    Clean {
        computer: String,
        id: String,
    },
    Record {
        entry: Box<LedEntry>,
    },
    Entries {
        leader_cwd: String,
    },
    /// Stops chats there, or removes them; remembered while their computer is away.
    End {
        chats: Vec<String>,
        drop: bool,
    },
    /// The leading chat was deleted here.
    Forget {
        leader: String,
    },
}

/// A folder of another computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedProject {
    pub path: String,
    /// `host/owner/name` of its origin.
    pub repository: Option<String>,
    pub trusted: bool,
}

/// Another computer as a leading chat sees it. What is absent was not told yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedComputer {
    pub id: String,
    pub name: String,
    pub online: bool,
    /// Its Flecten knows how to lead chats.
    pub able: bool,
    pub free_cores: Option<f64>,
    pub running: Option<f64>,
    pub models: Option<Vec<String>>,
    pub projects: Vec<LedProject>,
    /// The folder an earlier start made there for this project.
    pub made: Option<String>,
}

/// This computer in the same list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedSelf {
    pub name: String,
    pub free_cores: Option<f64>,
    pub running: f64,
}

/// The answer to `LedRequest::Computers`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LedComputers {
    #[serde(rename = "self")]
    pub this: LedSelf,
    pub computers: Vec<LedComputer>,
}

/// Commands of a runtime over there that a runtime here may send through the daemon.
const RELAYED: [&str; 4] = ["chat.move.known", "chats.led", "code.land", "code.pack"];

/// Whether a relayed command may have to wait for a new sandbox to be set up there.
pub fn makes_sandbox(command: &Value) -> bool {
    command["type"] == "code.land"
        || (command["type"] == "chats.led" && command["args"]["operation"] == "start")
}

fn id(text: &str, key: &str) -> Result<(), Issue> {
    len(text, 1, 200, "", key)
}

fn path(text: &str, key: &str) -> Result<(), Issue> {
    len(text, 1, 4096, "", key)
}

fn computer(text: &str) -> Result<(), Issue> {
    len(text, 1, 64, "", "computer")
}

fn package(text: &str) -> Result<(), Issue> {
    move_id(text, "", "id")
}

impl LedEntry {
    /// Checks the lengths that the shape alone does not express.
    pub fn check(&self) -> Result<(), Issue> {
        computer(&self.computer)?;
        len(&self.computer_name, 0, 80, "", "computerName")?;
        path(&self.cwd, "cwd")?;
        id(&self.chat, "chat")?;
        len(&self.title, 0, 200, "", "title")?;
        len(&self.model, 0, 400, "", "model")?;
        id(&self.leader, "leader")?;
        path(&self.leader_cwd, "leaderCwd")?;
        len(self.base.as_deref().unwrap_or_default(), 0, 64, "", "base")?;
        len(&self.state, 0, 32, "", "state")?;
        self.made.as_deref().map_or(Ok(()), package)
    }
}

impl LedRequest {
    /// Reads and validates an untrusted value.
    pub fn parse(input: Value) -> Result<Self, Issue> {
        let mut request: Self = read(input)?;
        match &mut request {
            Self::Computers { leader_cwd } | Self::Entries { leader_cwd } => {
                path(leader_cwd, "leaderCwd")?;
            }
            Self::Command {
                computer: at,
                cwd,
                command,
            } => {
                computer(at)?;
                path(cwd, "cwd")?;
                let kind = command["type"].as_str();
                let known = kind.is_some_and(|kind| RELAYED.contains(&kind));
                ensure(known, "command", "type", "This command is not relayed.")?;
            }
            Self::Folder {
                computer: at,
                id,
                leader_cwd,
            } => {
                computer(at)?;
                package(id)?;
                path(leader_cwd, "leaderCwd")?;
            }
            Self::Transfer {
                computer: at,
                id,
                file,
                ..
            } => {
                computer(at)?;
                package(id)?;
                file.validate("file")?;
            }
            Self::Clean { computer: at, id } => {
                computer(at)?;
                package(id)?;
            }
            Self::Record { entry } => entry.check()?,
            Self::End { chats, .. } => {
                ensure(chats.len() <= 200, "", "chats", "Too many chats.")?;
                chats.iter().try_for_each(|chat| id(chat, "chats"))?;
            }
            Self::Forget { leader } => id(leader, "leader")?,
        }
        Ok(request)
    }
}
