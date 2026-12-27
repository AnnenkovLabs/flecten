//! What the app remembers about sandboxes between runs.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::{Error, Result, json};
use fl_proto::check::{ensure, join, len, opt_len};
use fl_proto::{Issue, Validate, parsed, str_enum};
use serde::{Deserialize, Serialize};

use super::worktree::Worktree;

const ID_PREFIX: &str = "sb_";
/// More than one record can ever hold.
const MAX_RECORD_BYTES: u64 = 1024 * 1024;

str_enum!(
    /// Who works in a sandbox.
    SandboxOwnerKind {
        Subagent = "subagent",
        Chat = "chat",
    }
);

str_enum!(
    SandboxState {
        Active = "active",
        /// Its work is committed on the branch and nothing runs in it.
        Finished = "finished",
    }
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxOwner {
    pub kind: SandboxOwnerKind,
    /// For lists: the role of a subagent or the title of a chat.
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxRecord {
    pub id: String,
    /// Folder of the worktree.
    pub path: String,
    pub branch: String,
    /// Commit the sandbox was cut from.
    pub base: String,
    /// Top folder of the checkout the sandbox belongs to.
    pub repo: String,
    pub common_dir: String,
    /// First port of the leased block.
    pub port: u16,
    pub created_at: i64,
    pub owner: SandboxOwner,
    pub state: SandboxState,
    /// The changes were applied to the checkout, up to `applied_commit`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub applied: bool,
    /// The commit whose changes the checkout has: later work exists only in the sandbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_commit: Option<String>,
    /// A worktree the user made: removing the sandbox forgets it and leaves files and branch.
    #[serde(default, skip_serializing_if = "is_false")]
    pub external: bool,
    /// The branch was there before the sandbox or holds work that a move brought: it stays.
    #[serde(default, skip_serializing_if = "is_false")]
    pub keep_branch: bool,
    /// Files of the include list that its limits kept from being copied.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub left_out: usize,
}

impl SandboxRecord {
    /// The worktree this record is about.
    pub fn tree(&self) -> Worktree {
        Worktree {
            path: PathBuf::from(&self.path),
            branch: self.branch.clone(),
            base: self.base.clone(),
        }
    }
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature serde asks for"
)]
fn is_false(value: &bool) -> bool {
    !value
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature serde asks for"
)]
fn is_zero(value: &usize) -> bool {
    *value == 0
}

impl Validate for SandboxOwner {
    fn validate(&mut self, path: &str) -> std::result::Result<(), Issue> {
        len(&self.label, 0, 200, path, "label")?;
        opt_len(&self.session_id, 1, usize::MAX, path, "sessionId")
    }
}

impl Validate for SandboxRecord {
    fn validate(&mut self, path: &str) -> std::result::Result<(), Issue> {
        for (text, key) in [
            (&self.id, "id"),
            (&self.path, "path"),
            (&self.branch, "branch"),
            (&self.base, "base"),
            (&self.repo, "repo"),
            (&self.common_dir, "commonDir"),
        ] {
            len(text, 1, usize::MAX, path, key)?;
        }
        ensure(self.port > 0, path, "port", "Expected a port")?;
        ensure(self.created_at >= 0, path, "createdAt", "Expected a time")?;
        self.owner.validate(&join(path, "owner"))
    }
}

parsed!(SandboxRecord);

/// Ids come from outside too: only the form that `new_sandbox_id` makes names a file.
pub fn is_sandbox_id(id: &str) -> bool {
    id.strip_prefix(ID_PREFIX).is_some_and(|rest| {
        (8..=32).contains(&rest.len())
            && rest
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

pub fn new_sandbox_id() -> String {
    let random = fl_base::hash::random_bytes::<4>();
    format!("{ID_PREFIX}{}", fl_base::hash::hex(&random))
}

/// One JSON file per sandbox in the state folder of the project.
#[derive(Debug, Clone)]
pub struct SandboxRegistry {
    dir: PathBuf,
}

impl SandboxRegistry {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn save(&self, record: &SandboxRecord) -> Result<()> {
        fs::create_dir_all(&self.dir).map_err(|error| Error::file("create", &self.dir, error))?;
        let text = serde_json::to_string_pretty(record)? + "\n";
        fl_base::fs::write_atomic_sync(&self.file(&record.id), text.as_bytes(), None)
    }

    /// Nothing for an unknown id and for a file that is no record.
    pub fn read(&self, id: &str) -> Option<SandboxRecord> {
        if !is_sandbox_id(id) {
            return None;
        }
        let text = fl_base::fs::read_text(&self.file(id), MAX_RECORD_BYTES).ok()?;
        SandboxRecord::parse(json::parse(&text).ok()?).ok()
    }

    /// The oldest first.
    pub fn list(&self) -> Vec<SandboxRecord> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut records: Vec<SandboxRecord> = entries
            .filter_map(|entry| {
                let name = entry.ok()?.file_name();
                self.read(Path::new(&name).to_str()?.strip_suffix(".json")?)
            })
            .collect();
        records.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        records
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        if !is_sandbox_id(id) {
            return Ok(());
        }
        let file = self.file(id);
        match fs::remove_file(&file) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(Error::file("remove", &file, error))
            }
            _ => Ok(()),
        }
    }

    fn file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }
}
