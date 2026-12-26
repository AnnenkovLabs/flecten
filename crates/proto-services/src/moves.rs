//! Contract of moving a chat, its files and its history to another computer. At any moment
//! exactly one copy of the chat can take a turn.

use fl_proto::check::{count, ensure, join, len};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use crate::formats::{commit, hex_id};
use crate::server::computer_id;

/// `mv_` and 16 hex digits.
pub fn move_id(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    hex_id(text, "mv_", path, key)
}

str_enum!(
    /// Why a chat cannot move, for the window to translate. Nothing has changed on either computer.
    MoveErrorCode {
        /// A run, approval, question, subagent or background command is still open.
        Busy = "busy",
        /// A Lines chat or a chat that already moved away.
        Fixed = "fixed",
        NoGit = "no_git",
        Merge = "merge",
        /// A submodule has changes or commits that exist only here.
        Submodule = "submodule",
        /// Changed files are kept by Git LFS and their content is only here.
        Lfs = "lfs",
        /// The folder without Git holds links, special files or too many files.
        Folder = "folder",
        TooLarge = "too_large",
        NoSpace = "no_space",
        /// Files changed while they were being packed.
        Changed = "changed",
        Offline = "offline",
        Outdated = "outdated",
        /// The other computer already refused or took back this move.
        Closed = "closed",
        Failed = "failed",
    }
);

/// What the person should know before moving.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoveLook {
    /// Reasons that stop the move, empty when it can start.
    pub problems: Vec<MoveErrorCode>,
    pub title: String,
    /// Null for a folder without Git.
    #[serde(deserialize_with = "Option::deserialize")]
    pub branch: Option<String>,
    /// Files with uncommitted changes, new files included.
    pub changed: u64,
    /// `host/owner/name` of origin, or null.
    #[serde(deserialize_with = "Option::deserialize")]
    pub repository: Option<String>,
    /// Ignored files listed in `.worktreeinclude`: they travel only on request.
    pub ignored: Vec<String>,
    /// Messages waiting in the queue travel along.
    pub queued: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub model: Option<String>,
}

str_enum!(MoveFileName { Chat = "chat.bundle", Code = "code.bundle" });

/// One file of a package. Both are git bundles, so git checks every object on arrival.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoveFile {
    pub name: MoveFileName,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoveOrigin {
    pub name: String,
    pub cwd: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoveGit {
    #[serde(deserialize_with = "Option::deserialize")]
    pub branch: Option<String>,
    /// Commit the checkout is on.
    pub tip: String,
    /// Commit on top of `tip` with the working tree as it was.
    pub work: String,
    /// Tree of the staging area.
    pub index: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub origin: Option<String>,
    /// The project is this folder inside the repository, "" for its top.
    pub prefix: String,
    pub submodules: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveManifest {
    /// Always 1.
    pub version: u8,
    pub id: String,
    pub session_id: String,
    pub title: String,
    pub from: MoveOrigin,
    pub files: Vec<MoveFile>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub git: Option<MoveGit>,
}

str_enum!(
    /// `returned`: into the unchanged folder it once left.
    MovePlace { Returned = "returned", Sandbox = "sandbox", Folder = "folder" }
);

/// Answer of the computer that received the chat; the same for every repeat of the same move.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveLanded {
    pub id: String,
    pub session_id: String,
    pub cwd: String,
    /// Folder the chat works in: `cwd`, its old folder there, or a separate working copy.
    pub folder: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub branch: Option<String>,
    pub place: MovePlace,
    pub at: String,
}

str_enum!(
    /// `leaving` and `left` chats take no turns here.
    MoveMarkState { Leaving = "leaving", Left = "left", Arrived = "arrived" }
);

/// The other computer; `location` is null for the computer of the daemon itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovePeer {
    #[serde(deserialize_with = "Option::deserialize")]
    pub location: Option<String>,
    pub name: String,
    pub cwd: String,
}

/// The state of the folder when the chat left it, so that it can return into the same folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoveLeft {
    pub folder: String,
    pub tip: String,
    pub tree: String,
}

/// Kept as `move.json` in the folder of the session. Absent for a chat that never moved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoveMark {
    pub id: String,
    pub state: MoveMarkState,
    pub peer: MovePeer,
    pub at: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub left: Option<MoveLeft>,
}

str_enum!(MovePhase { Packing = "packing", Sending = "sending", Landing = "landing", Finishing = "finishing" });
str_enum!(
    /// `unknown`: the other computer went away before it said whether the chat arrived.
    MoveState { Moving = "moving", Unknown = "unknown", Done = "done", Failed = "failed" }
);

/// One end of a move; `cwd` of the target is null until a new folder was made for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoveEnd {
    #[serde(deserialize_with = "Option::deserialize")]
    pub location: Option<String>,
    pub name: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub cwd: Option<String>,
}

/// A move as the daemon tells it to every window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Move {
    pub id: String,
    pub session_id: String,
    pub title: String,
    pub from: MoveEnd,
    pub to: MoveEnd,
    pub state: MoveState,
    pub phase: MovePhase,
    pub bytes: u64,
    pub total: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub error: Option<MoveErrorCode>,
    /// What git or the system said.
    #[serde(deserialize_with = "Option::deserialize")]
    pub detail: Option<String>,
    pub started_at: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub landed: Option<MoveLanded>,
}

fn location(id: &Option<String>, path: &str) -> Result<(), Issue> {
    id.as_deref()
        .map_or(Ok(()), |id| computer_id(id, path, "location"))
}

impl Validate for MoveLook {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        count(self.ignored.len(), 0, 200, path, "ignored")
    }
}

impl Validate for MoveFile {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        len(&self.sha256, 64, 64, path, "sha256")
    }
}

impl Validate for MoveManifest {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        ensure(self.version == 1, path, "version", "Expected 1")?;
        move_id(&self.id, path, "id")?;
        len(&self.session_id, 1, usize::MAX, path, "sessionId")?;
        count(self.files.len(), 1, 2, path, "files")?;
        self.files.validate(&join(path, "files"))?;
        if let Some(git) = &self.git {
            let at = join(path, "git");
            commit(&git.tip, &at, "tip")?;
            commit(&git.work, &at, "work")?;
            commit(&git.index, &at, "index")?;
        }
        Ok(())
    }
}

impl Validate for MoveLanded {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        move_id(&self.id, path, "id")
    }
}

impl Validate for MoveMark {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        move_id(&self.id, path, "id")?;
        location(&self.peer.location, &join(path, "peer"))?;
        if let Some(left) = &self.left {
            let at = join(path, "left");
            commit(&left.tip, &at, "tip")?;
            commit(&left.tree, &at, "tree")?;
        }
        Ok(())
    }
}

impl Validate for Move {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        move_id(&self.id, path, "id")?;
        ensure(
            self.from.cwd.is_some(),
            path,
            "from.cwd",
            "Expected a string",
        )?;
        location(&self.from.location, &join(path, "from"))?;
        location(&self.to.location, &join(path, "to"))?;
        self.landed.validate(&join(path, "landed"))
    }
}

parsed!(MoveLook, MoveFile, MoveManifest, MoveLanded, MoveMark, Move);
