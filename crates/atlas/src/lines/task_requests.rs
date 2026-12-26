//! Arguments of the tools that give tasks to other chats and look after them.

use fl_base::{Error, Result, utf16};
use fl_proto::question::QuestionAnswer;
/// The mode a delegated task runs in.
pub use fl_proto_services::lines::LinesTaskMode as RunMode;
use serde::Deserialize;
use serde_json::Value;

use super::records::typed;

fn yes() -> bool {
    true
}

/// A task for a new chat.
#[derive(Debug, Clone, Deserialize)]
pub struct Delegate {
    pub project: String,
    pub title: String,
    pub brief: String,
    pub attach: Option<Vec<String>>,
    #[serde(default = "yes")]
    pub sandbox: bool,
    pub mode: Option<RunMode>,
}

impl Delegate {
    /// Reads and checks the arguments of the tool.
    pub fn parse(value: Value) -> Result<Self> {
        let delegate: Self = typed(value)?;
        let ok = (1..=140).contains(&utf16::len(&delegate.title))
            && !delegate.brief.is_empty()
            && delegate
                .attach
                .as_ref()
                .is_none_or(|files| files.len() <= 8);
        match ok {
            true => Ok(delegate),
            false => Err(Error::invalid(
                "Invalid task: check title, brief and attach",
            )),
        }
    }
}

/// What to do with tasks; the first four only read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskOperation {
    Projects,
    List,
    Unfinished,
    Status,
    Steer,
    Continue,
    Stop,
    Answer,
    Approve,
    Apply,
}

impl TaskOperation {
    /// Whether the operation changes nothing.
    pub fn reads(self) -> bool {
        matches!(
            self,
            Self::Projects | Self::List | Self::Unfinished | Self::Status
        )
    }
}

/// The person's verdict on an approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskDecision {
    AllowOnce,
    Deny,
}

/// A request about running or finished tasks.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRequest {
    pub operation: TaskOperation,
    pub project: Option<String>,
    pub session_id: Option<String>,
    pub sandbox_id: Option<String>,
    pub text: Option<String>,
    pub all: Option<bool>,
    pub approval_id: Option<String>,
    pub question_id: Option<String>,
    pub answers: Option<Vec<QuestionAnswer>>,
    pub decision: Option<TaskDecision>,
    pub feedback: Option<String>,
}
