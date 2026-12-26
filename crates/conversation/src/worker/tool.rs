//! The tools between the halves of a chat: `worker` of the Talker, `criterion` and `ask_talker` of
//! the Worker.

use std::sync::Arc;

use fl_base::json::stringify;
use fl_base::strings::trim;
use fl_base::{BoxFuture, Error, Result, schema, utf16};
use fl_events::ToolResult;
use fl_ports::{ArgumentIssue, ArgumentStep, Pace, PaceMode, Tool, ToolContext, ToolSpec};
use fl_proto::Validate;
use fl_proto::worker_assignment::{CriterionReport, WorkerAcceptance, WorkerAssignment};
use serde::Deserialize;
use serde_json::Value;

use crate::acceptance::criterion_reply;

const RESTART_MESSAGE_LIMIT: usize = 8000;

/// A file that the Talker hands to the Worker.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WorkerAttachment {
    /// As the user's message shows it.
    pub path: String,
    /// What the Worker should do with it.
    pub comment: Option<String>,
}

/// What the halves of a chat ask of each other.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkerRequest {
    Start {
        pace: Pace,
        task: Option<String>,
        assignment: Option<Box<WorkerAssignment>>,
        attachments: Vec<WorkerAttachment>,
    },
    Steer {
        message: String,
        attachments: Vec<WorkerAttachment>,
    },
    Resume {
        pace: Pace,
    },
    Status,
    Stop,
    Kill {
        incident_id: String,
    },
    Rollback {
        checkpoint_id: String,
    },
    Restart {
        incident_id: String,
        message: String,
    },
    /// The Worker reads its criteria.
    Criteria,
    Report(Vec<CriterionReport>),
    /// The Worker reads the conversation of the Talker with the user or asks about it.
    AskTalker {
        question: Option<String>,
        peek: bool,
        limit: Option<usize>,
    },
}

/// Carries out a request of one of these tools.
pub type ExecuteWorker =
    Arc<dyn Fn(WorkerRequest, ToolContext) -> BoxFuture<'static, Result<Value>> + Send + Sync>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkerArgs {
    operation: String,
    #[serde(flatten)]
    pace: PaceArgs,
    task: Option<String>,
    assignment: Option<WorkerAssignment>,
    #[serde(default)]
    attachments: Vec<WorkerAttachment>,
    message: Option<String>,
    incident_id: Option<String>,
    checkpoint_id: Option<String>,
}

#[derive(Deserialize)]
struct PaceArgs {
    mode: Option<PaceMode>,
    seconds: Option<f64>,
}

#[derive(Deserialize)]
struct CriterionArgs {
    operation: String,
    report: Option<CriterionReport>,
    reports: Option<Vec<CriterionReport>>,
}

#[derive(Deserialize)]
struct QuestionArgs {
    question: Option<String>,
    peek: Option<bool>,
    limit: Option<f64>,
}

type Refused = Vec<ArgumentIssue>;

fn issue(path: &[&str], message: impl Into<String>) -> Refused {
    let keys = path.iter().flat_map(|part| part.split('.'));
    vec![ArgumentIssue {
        path: keys
            .filter(|key| !key.is_empty())
            .map(|key| ArgumentStep::Key(key.to_owned()))
            .collect(),
        message: message.into(),
        unknown_keys: Vec::new(),
    }]
}

fn read<T: serde::de::DeserializeOwned>(args: &Value) -> std::result::Result<T, Refused> {
    T::deserialize(args).map_err(|error| issue(&[], error.to_string()))
}

fn required<T>(value: Option<T>, key: &str) -> std::result::Result<T, Refused> {
    value.ok_or_else(|| issue(&[key], "Required field is missing"))
}

fn worker_request(args: &Value) -> std::result::Result<WorkerRequest, Refused> {
    let mut args: WorkerArgs = read(args)?;
    for attachment in &mut args.attachments {
        attachment.path = trim(&attachment.path).to_owned();
        if attachment.path.is_empty() {
            return Err(issue(&["attachments"], "An attachment needs its path."));
        }
        let comment = attachment.comment.as_deref().map(trim);
        attachment.comment = comment.filter(|text| !text.is_empty()).map(str::to_owned);
    }
    if let Some(assignment) = &mut args.assignment {
        assignment
            .validate("")
            .map_err(|found| issue(&["assignment", &found.path], found.message))?;
    }
    let pace = Pace {
        mode: args.pace.mode,
        seconds: args.pace.seconds,
    };
    Ok(match args.operation.as_str() {
        "start" => {
            let has_task = args
                .task
                .as_deref()
                .is_some_and(|task| !trim(task).is_empty());
            if !has_task && args.assignment.is_none() {
                return Err(issue(
                    &["task"],
                    "To start work, provide a nonempty task or a structured assignment.",
                ));
            }
            WorkerRequest::Start {
                pace,
                task: args.task,
                assignment: args.assignment.map(Box::new),
                attachments: args.attachments,
            }
        }
        "steer" => WorkerRequest::Steer {
            message: required(args.message, "message")?,
            attachments: args.attachments,
        },
        "resume" => WorkerRequest::Resume { pace },
        "status" => WorkerRequest::Status,
        "stop" => WorkerRequest::Stop,
        "kill" => WorkerRequest::Kill {
            incident_id: required(args.incident_id, "incidentId")?,
        },
        "rollback" => WorkerRequest::Rollback {
            checkpoint_id: required(args.checkpoint_id, "checkpointId")?,
        },
        "restart" => {
            let incident_id = required(args.incident_id, "incidentId")?;
            let message = required(args.message, "message")?;
            let message = trim(&message).to_owned();
            if !(1..=RESTART_MESSAGE_LIMIT).contains(&utf16::len(&message)) {
                let limits = "A restart needs a message of 1 to 8000 characters.";
                return Err(issue(&["message"], limits));
            }
            WorkerRequest::Restart {
                incident_id,
                message,
            }
        }
        _ => return Err(issue(&["operation"], "Unknown operation.")),
    })
}

fn criterion_request(args: &Value) -> std::result::Result<WorkerRequest, Refused> {
    let args: CriterionArgs = read(args)?;
    if args.operation == "list" {
        return Ok(WorkerRequest::Criteria);
    }
    let mut reports = match (args.report, args.reports) {
        (Some(report), None) => vec![report],
        (None, Some(reports)) => reports,
        _ => return Err(issue(&[], "Provide exactly one of report or reports")),
    };
    for report in &mut reports {
        report
            .validate("")
            .map_err(|found| issue(&["report", &found.path], found.message))?;
    }
    Ok(WorkerRequest::Report(reports))
}

fn question_request(args: &Value) -> std::result::Result<WorkerRequest, Refused> {
    let args: QuestionArgs = read(args)?;
    let question = args.question.as_deref().map(trim);
    if question.is_some_and(str::is_empty) {
        return Err(issue(&["question"], "Write a question or leave it out."));
    }
    Ok(WorkerRequest::AskTalker {
        question: question.map(str::to_owned),
        peek: args.peek == Some(true),
        // The schema allows whole numbers from 1 to 50.
        limit: args.limit.map(|limit| limit as usize),
    })
}

#[derive(Clone, Copy)]
enum Kind {
    Worker,
    Criterion,
    AskTalker,
}

impl Kind {
    fn request(self, args: &Value) -> std::result::Result<WorkerRequest, Refused> {
        match self {
            Self::Worker => worker_request(args),
            Self::Criterion => criterion_request(args),
            Self::AskTalker => question_request(args),
        }
    }

    /// What the model reads of the answer.
    fn result(self, data: Value, whole: bool) -> ToolResult {
        let output = match self {
            Self::Worker => stringify(&data),
            Self::Criterion => {
                criterion_reply(WorkerAcceptance::deserialize(&data).ok().as_ref(), whole)
            }
            Self::AskTalker => {
                let answer = data.as_str().filter(|answer| !trim(answer).is_empty());
                return match answer {
                    Some(answer) => ToolResult {
                        ok: true,
                        output: answer.to_owned(),
                        ..ToolResult::default()
                    },
                    None => ToolResult {
                        error: Some("Talker did not provide an answer.".to_owned()),
                        ..ToolResult::default()
                    },
                };
            }
        };
        ToolResult {
            ok: true,
            output,
            data: Some(data),
            ..ToolResult::default()
        }
    }
}

struct RoleTool {
    kind: Kind,
    spec: ToolSpec,
    execute: ExecuteWorker,
}

impl Tool for RoleTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn refine(&self, args: Value) -> std::result::Result<Value, Vec<ArgumentIssue>> {
        self.kind.request(&args).map(|_| args)
    }

    fn execute(&self, args: Value, context: ToolContext) -> BoxFuture<'static, Result<ToolResult>> {
        let request = match self.kind.request(&args) {
            Ok(request) => request,
            Err(issues) => {
                let first = issues.into_iter().next().map(|issue| issue.message);
                let error = Error::invalid(first.unwrap_or_default());
                return Box::pin(std::future::ready(Err(error)));
            }
        };
        let kind = self.kind;
        let whole = request == WorkerRequest::Criteria;
        let answer = (self.execute)(request, context);
        Box::pin(async move { Ok(kind.result(answer.await?, whole)) })
    }
}

fn tool(kind: Kind, schema: &str, execute: &ExecuteWorker) -> Result<Arc<dyn Tool>> {
    Ok(Arc::new(RoleTool {
        kind,
        spec: ToolSpec::parse(schema)?,
        execute: execute.clone(),
    }))
}

/// Starts and steers the Worker.
pub(crate) fn worker_tool(execute: &ExecuteWorker) -> Result<Arc<dyn Tool>> {
    tool(Kind::Worker, &schema!("tools/worker.json"), execute)
}

/// Reports evidence. It cannot change the assignment or control another execution.
pub(crate) fn criterion_tool(execute: &ExecuteWorker) -> Result<Arc<dyn Tool>> {
    tool(Kind::Criterion, &schema!("tools/criterion.json"), execute)
}

/// Asks the Talker about the conversation with the user.
pub(crate) fn ask_talker_tool(execute: &ExecuteWorker) -> Result<Arc<dyn Tool>> {
    tool(Kind::AskTalker, &schema!("tools/ask_talker.json"), execute)
}
