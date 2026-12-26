//! What a tool result tells about a job on another machine.

use serde::Deserialize;
use serde_json::Value;

/// A job that a tool started or asked about.
pub(super) struct RemoteJob {
    pub(super) id: String,
    /// It may still be at work: it runs, starts, or nobody could ask it.
    pub(super) may_run: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    target: Target,
    #[serde(rename = "directory")]
    _directory: String,
    argv: Vec<String>,
    state: Option<Snapshot>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    host: String,
    user: Option<String>,
    port: Option<u16>,
    cwd: String,
    python: Option<String>,
}

#[derive(Deserialize)]
struct Snapshot {
    #[serde(rename = "id")]
    _id: String,
    #[serde(rename = "argv")]
    _argv: Vec<String>,
    #[serde(rename = "cwd")]
    _cwd: String,
    status: Status,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Starting,
    Running,
    Uncertain,
    Exited,
    Failed,
    Stopped,
}

impl RemoteJob {
    /// `None` when the record is damaged, so nothing can be said about the job.
    pub(super) fn read(record: &Value) -> Option<Self> {
        let record = Record::deserialize(record).ok()?;
        let valid = is_job_id(&record.id)
            && is_target(&record.target)
            && (1..=1000).contains(&record.argv.len())
            && record.argv.iter().all(|word| !word.contains('\0'));
        let may_run = record.state.is_none_or(|state| {
            matches!(
                state.status,
                Status::Starting | Status::Running | Status::Uncertain
            )
        });
        valid.then_some(Self {
            id: record.id,
            may_run,
        })
    }
}

fn is_job_id(id: &str) -> bool {
    id.strip_prefix("remote-").is_some_and(|rest| {
        rest.len() == 36
            && rest
                .bytes()
                .all(|b| matches!(b, b'a'..=b'f' | b'0'..=b'9' | b'-'))
    })
}

fn is_target(target: &Target) -> bool {
    let name = |text: &str, first: &[u8], rest: &[u8]| {
        let is_in =
            |byte: u8, others: &[u8]| byte.is_ascii_alphanumeric() || others.contains(&byte);
        text.bytes().next().is_some_and(|byte| is_in(byte, first))
            && text.bytes().all(|byte| is_in(byte, rest))
    };
    let path = |text: &str| (1..=4096).contains(&text.len()) && !text.contains('\0');
    target.host.len() <= 253
        && name(&target.host, b"", b".:-")
        && target
            .user
            .as_deref()
            .is_none_or(|user| name(user, b"_", b"_.-"))
        && target.port != Some(0)
        && target.cwd.starts_with('/')
        && path(&target.cwd)
        && target.python.as_deref().is_none_or(path)
}
