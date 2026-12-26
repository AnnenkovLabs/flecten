//! What the events of one chat say: whether the person has to be told, and of what.

use std::collections::HashSet;

use fl_base::utf16;
use fl_proto_services::remote::RemotePushKind;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Approval {
    pub id: String,
    #[serde(default)]
    pub human_only: Option<bool>,
    #[serde(default)]
    pub risks: Option<Vec<serde_json::Value>>,
}

impl Approval {
    /// Whether only the chat may answer it.
    pub(crate) fn guarded(&self) -> bool {
        self.human_only == Some(true) || self.risks.as_ref().is_some_and(|risks| !risks.is_empty())
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct Id {
    pub id: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum Request {
    #[serde(rename = "approval.requested")]
    ApprovalRequested { approval: Approval },
    #[serde(rename = "approval.resolved")]
    ApprovalResolved { id: String },
    #[serde(rename = "question.requested")]
    QuestionRequested { question: Id },
    #[serde(rename = "question.resolved")]
    QuestionResolved { resolution: Id },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum WorkerEvent {
    #[serde(rename = "session.started")]
    Started,
    #[serde(rename = "session.finished")]
    Finished,
    #[serde(rename = "subagent.event")]
    Subagent { event: Request },
    #[serde(untagged)]
    Request(Request),
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StopReason {
    Done,
    End,
    Error,
    Budget,
    MaxTurns,
    Stopped,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Finished {
    #[serde(rename = "stopReason")]
    pub stop_reason: StopReason,
}

#[derive(Debug, Deserialize)]
pub(crate) enum RunFailed {
    #[serde(rename = "run_failed")]
    RunFailed,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum ChatEvent {
    #[serde(rename = "session.started")]
    Started {
        prompt: String,
        #[serde(default)]
        internal: Option<bool>,
        #[serde(default)]
        role: Option<String>,
        #[serde(default)]
        actor: Option<String>,
        #[serde(default)]
        origin: Option<serde_json::Value>,
        #[serde(default)]
        resumed: Option<bool>,
        #[serde(default)]
        continuation: Option<bool>,
    },
    #[serde(rename = "session.titled")]
    Titled { title: String },
    #[serde(rename = "subagent.event")]
    Subagent { event: Request },
    #[serde(rename = "worker.event")]
    Worker { event: WorkerEvent },
    #[serde(rename = "session.finished")]
    Finished { result: Finished },
    #[serde(rename = "error")]
    Failed {
        #[serde(rename = "code")]
        _code: RunFailed,
    },
    #[serde(untagged)]
    Request(Request),
}

#[derive(Debug, Default)]
pub(crate) struct Turn {
    pub title: String,
    pub prompt: String,
    worker_running: bool,
    excluded: bool,
    /// Another agent wrote the run: it reports to that chat, and only approvals are the user's.
    delegated: bool,
    /// A task a line started: the line asks the person itself, and only when it is critical.
    task: bool,
    ended: bool,
    /// The approval that the last `approval` notice is about.
    pub asked: Option<Approval>,
    approvals: HashSet<String>,
    questions: HashSet<String>,
}

impl Turn {
    fn request(&mut self, request: Request) -> Option<RemotePushKind> {
        match request {
            Request::ApprovalResolved { id } => {
                self.approvals.remove(&id);
            }
            Request::QuestionResolved { resolution } => {
                self.questions.remove(&resolution.id);
            }
            Request::ApprovalRequested { approval } => {
                if !self.excluded && !self.task && self.approvals.insert(approval.id.clone()) {
                    self.asked = Some(approval);
                    return Some(RemotePushKind::Approval);
                }
            }
            Request::QuestionRequested { question } => {
                if !self.excluded && !self.delegated && self.questions.insert(question.id) {
                    return Some(RemotePushKind::Question);
                }
            }
        }
        None
    }

    fn end(&mut self, kind: Option<RemotePushKind>) -> Option<RemotePushKind> {
        if self.excluded || self.delegated || self.ended {
            return None;
        }
        self.ended = true;
        kind.filter(|_| !self.worker_running)
    }

    pub(crate) fn update(&mut self, event: ChatEvent) -> Option<RemotePushKind> {
        match event {
            ChatEvent::Worker { event } => match event {
                WorkerEvent::Started => self.worker_running = true,
                WorkerEvent::Finished => self.worker_running = false,
                WorkerEvent::Subagent { event } | WorkerEvent::Request(event) => {
                    return self.request(event);
                }
            },
            ChatEvent::Subagent { event } | ChatEvent::Request(event) => {
                return self.request(event);
            }
            ChatEvent::Started {
                prompt,
                internal,
                role,
                actor,
                origin,
                resumed,
                continuation,
            } => {
                self.ended = false;
                self.excluded =
                    role.as_deref() == Some("worker") || actor.as_deref() == Some("twin");
                self.delegated = actor.as_deref() == Some("agent");
                self.task = origin.is_some_and(|origin| origin == "lines");
                let own = [internal, resumed, continuation]
                    .iter()
                    .all(|flag| *flag != Some(true));
                if !self.excluded && !self.delegated && own && self.prompt.is_empty() {
                    utf16::head(&prompt, 60).clone_into(&mut self.prompt);
                }
            }
            ChatEvent::Titled { title } => self.title = title,
            ChatEvent::Failed { .. } => return self.end(Some(RemotePushKind::Failed)),
            ChatEvent::Finished { result } => {
                return self.end(match result.stop_reason {
                    StopReason::Stopped => None,
                    StopReason::Done | StopReason::End => Some(RemotePushKind::Done),
                    _ => Some(RemotePushKind::Failed),
                });
            }
        }
        None
    }
}
