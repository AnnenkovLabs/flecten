//! Jobs on other machines as they are kept in the folder of the session.

use std::path::PathBuf;

use fl_base::fs::{read_dir_sorted, read_optional, write_atomic};
use fl_base::json::{js_f64_opt, parse_as, stringify};
use fl_base::{Error, Result, task};
use fl_ports::ToolContext;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const MAX_ARGUMENTS: usize = 1000;
const MAX_RECORD_BYTES: u64 = 16 * 1024 * 1024;

/// A machine that runs a job, reached over SSH.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoteTarget {
    pub host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default = "ssh_port")]
    pub port: u16,
    pub cwd: String,
    #[serde(default = "python")]
    pub python: String,
}

fn ssh_port() -> u16 {
    22
}

fn python() -> String {
    "python3".to_owned()
}

/// What a target is checked against.
pub(crate) fn remote_target_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "host": {
                "type": "string",
                "minLength": 1,
                "maxLength": 253,
                "pattern": "^[A-Za-z0-9][A-Za-z0-9.:-]*$",
            },
            "user": { "type": "string", "pattern": "^[A-Za-z0-9_][A-Za-z0-9_.-]*$" },
            "port": { "type": "integer", "minimum": 1, "maximum": 65535, "default": 22 },
            "cwd": { "type": "string", "maxLength": 4096, "pattern": "^/[^\\u0000]*$" },
            "python": {
                "type": "string",
                "minLength": 1,
                "maxLength": 4096,
                "pattern": "^[^\\u0000]*$",
                "default": "python3",
            },
        },
        "required": ["host", "cwd"],
        "additionalProperties": false,
    })
}

/// What the program and arguments of a job are checked against.
pub(crate) fn argv_schema() -> Value {
    json!({
        "type": "array",
        "items": { "type": "string", "pattern": "^[^\\u0000]*$" },
        "minItems": 1,
        "maxItems": MAX_ARGUMENTS,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum RemoteStatus {
    Starting,
    Running,
    Exited,
    Failed,
    Stopped,
    Uncertain,
}

impl RemoteStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Exited => "exited",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
            Self::Uncertain => "uncertain",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct RemoteOutput {
    pub stdout: String,
    pub stderr: String,
}

/// What the runner on the other machine tells about a job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RemoteSnapshot {
    pub id: String,
    pub argv: Vec<String>,
    pub cwd: String,
    pub status: RemoteStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child_pid: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_identity: Option<String>,
    #[serde(
        default,
        serialize_with = "js_f64_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub started_at: Option<f64>,
    #[serde(
        default,
        serialize_with = "js_f64_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub finished_at: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<RemoteOutput>,
}

/// A job with the last state it was seen in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RemoteJob {
    pub id: String,
    pub target: RemoteTarget,
    /// Folder of the job on the other machine.
    pub directory: String,
    pub argv: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<RemoteSnapshot>,
}

/// `remote-` and a UUID. The id names a file, so nothing else may pass.
pub(super) fn is_job_id(id: &str) -> bool {
    id.strip_prefix("remote-").is_some_and(|rest| {
        rest.len() == 36
            && rest
                .bytes()
                .all(|byte| matches!(byte, b'a'..=b'f' | b'0'..=b'9' | b'-'))
    })
}

fn folder(context: &ToolContext) -> PathBuf {
    let session = context.log_dir.parent().unwrap_or(&context.log_dir);
    session.join("remote-jobs")
}

fn path(context: &ToolContext, id: &str) -> PathBuf {
    folder(context).join(format!("{id}.json"))
}

fn read(path: &std::path::Path) -> Result<Option<RemoteJob>> {
    let Some(bytes) = read_optional(path, MAX_RECORD_BYTES)? else {
        return Ok(None);
    };
    let job: RemoteJob = parse_as(&fl_base::strings::lossy(bytes))?;
    if !is_job_id(&job.id) || job.argv.is_empty() || job.target.host.starts_with('-') {
        return Err(Error::invalid("The record of the remote job is damaged"));
    }
    Ok(Some(job))
}

/// The record of a job, or nothing when this session has none.
pub(super) async fn load(context: &ToolContext, id: &str) -> Result<Option<RemoteJob>> {
    let path = path(context, id);
    task::blocking("record of a remote job", Box::new(move || read(&path))).await
}

pub(super) async fn save(context: &ToolContext, job: &RemoteJob) -> Result<()> {
    let text = stringify(&serde_json::to_value(job)?);
    write_atomic(
        &path(context, &job.id),
        text.into_bytes(),
        Some(0o600),
        &context.signal,
    )
    .await
}

/// Every job the session sent to another machine. Damaged records are left out.
pub(super) async fn saved_jobs(context: &ToolContext) -> Result<Vec<RemoteJob>> {
    let folder = folder(context);
    let work = move || {
        if !folder.exists() {
            return Ok(Vec::new());
        }
        let entries = read_dir_sorted(&folder)?;
        let records = entries.iter().filter(|entry| entry.name.ends_with(".json"));
        Ok(records
            .filter_map(|entry| read(&entry.path).ok()?)
            .collect())
    };
    task::blocking("records of remote jobs", Box::new(work)).await
}
