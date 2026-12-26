//! What waits for the person, from every line.

use std::sync::{Arc, Mutex};

use fl_atlas::lines::{Journal, LedgerKey, TaskDecision, TaskOperation};
use fl_base::{BoxFuture, Error, Result, time, utf16};
use fl_events::approval::ApprovalChoice;
use fl_events::{Command, RoutedCommand};
use fl_proto::question::QuestionItem;
use fl_proto_services::lines::{
    LinesDecision, LinesInboxItem, LinesInboxKind, LinesJournalKind, LinesTask, LinesThreadStatus,
    LinesWaitingOn,
};
use fl_proto_services::lines_acts::LinesAct;
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::Value;

use crate::line::Line;
use crate::lock;
use crate::requests::{Pending, Response, ThreadAnswer};
use crate::runtime::LinesRuntime;
use crate::tasks::request;

/// An item with what the window needs to answer it in place.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxItem {
    #[serde(flatten)]
    pub item: LinesInboxItem,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<QuestionItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
}

fn head(text: &str, max: usize) -> String {
    utf16::head(text, max).to_owned()
}

fn item_id(kind: LinesInboxKind, line_id: &str, request_id: &str) -> String {
    format!("{}:{line_id}:{request_id}", kind.as_str())
}

fn item_of(
    line_id: &str,
    session_id: &str,
    pending: &Pending,
    task: Option<&LinesTask>,
) -> InboxItem {
    let session_id = task.map_or(session_id, |task| &task.session_id);
    let mut item = LinesInboxItem {
        id: String::new(),
        line_id: line_id.to_owned(),
        kind: LinesInboxKind::Approval,
        title: String::new(),
        detail: String::new(),
        at: String::new(),
        project: task.map(|task| task.project.clone()),
        session_id: Some(session_id.to_owned()),
        request_id: None,
        options: None,
        task: task.map(|task| task.title.clone()),
        action: None,
        explanation: None,
        risks: None,
        cwd: None,
    };
    let (mut questions, mut call_id) = (None, None);
    let request_id = match pending {
        Pending::Approval { approval } => {
            let detail = match approval.target.is_empty() {
                true => &approval.tool,
                false => &approval.target,
            };
            item.title = head(&approval.tool, 200);
            item.detail = head(detail, 2000);
            item.at = time::iso(approval.created_at.unwrap_or_else(time::now_ms));
            item.action = approval.action.clone();
            item.explanation = approval.explanation.as_deref().map(|text| head(text, 200));
            item.risks = approval.risks.clone();
            item.cwd = approval.cwd.clone();
            call_id = approval.call_id.clone();
            &approval.id
        }
        Pending::Question { question } => {
            let texts: Vec<_> = question
                .questions
                .iter()
                .map(|q| q.question.as_str())
                .collect();
            let options = question.questions.iter().flat_map(|q| &q.options);
            item.kind = match task {
                Some(_) => LinesInboxKind::Question,
                None => LinesInboxKind::Ask,
            };
            let header = question.questions.first().map(|q| q.header.as_str());
            item.title = head(header.unwrap_or_default(), 200);
            item.detail = head(&texts.join("\n"), 2000);
            item.at = time::iso(question.created_at);
            item.options = Some(options.map(|option| option.label.clone()).collect());
            questions = Some(question.questions.clone());
            &question.id
        }
    };
    item.id = item_id(item.kind, line_id, request_id);
    item.request_id = Some(request_id.clone());
    InboxItem {
        item,
        questions,
        call_id,
    }
}

/// What the person did with a request, for the activity list.
fn answered(item: &LinesInboxItem, response: &Response) -> Journal {
    let reason = match response {
        Response::Approval { approval, .. } => match approval {
            TaskDecision::Deny => "deny".to_owned(),
            TaskDecision::AllowOnce => "allow_once".to_owned(),
        },
        Response::Thread { thread, reason } => {
            let status = match thread {
                ThreadAnswer::Done => "done",
                ThreadAnswer::Cancelled => "cancelled",
            };
            format!("{status}: {reason}")
        }
        Response::Answers { .. } => format!("Answered {}", item.kind.as_str()),
    };
    let mut row = Journal::new(
        LinesJournalKind::Action,
        item.title.as_str(),
        reason,
        LinesDecision::Silent,
    );
    row.background = false;
    let entry = &mut row.entry;
    if let Response::Thread { thread, reason } = response {
        entry.act = Some(match thread {
            ThreadAnswer::Done => LinesAct::PersonDone,
            ThreadAnswer::Cancelled => LinesAct::PersonCancelled,
        });
        entry.note = Some(reason.clone());
        return row;
    }
    // The line's own requests come from these two tools; a question already has a header in words.
    let own = match item.title.as_str() {
        "github" => Some("GitHub"),
        "desktop" => Some("Flamewake"),
        _ => None,
    };
    entry.title = item.task.clone().or_else(|| own.map(str::to_owned));
    entry.project = item.project.clone();
    entry.act = Some(LinesAct::PersonAnswered);
    if let Response::Approval { approval, .. } = response {
        entry.act = Some(match approval {
            TaskDecision::Deny => LinesAct::PersonDenied,
            TaskDecision::AllowOnce => LinesAct::PersonAllowed,
        });
        entry.note = Some(item.detail.clone());
    }
    row
}

/// The requests of tasks and of the lines themselves. Threads that wait on the person are added
/// when it is listed.
#[derive(Default)]
pub struct Inbox(Mutex<IndexMap<String, InboxItem>>);

impl Inbox {
    /// Adds a request. `task` is the task that asks; without one the line itself does.
    pub(crate) fn add(&self, line: &Line, pending: &Pending, task: Option<&LinesTask>) {
        let item = item_of(&line.id, &line.session_id, pending, task);
        lock(&self.0).insert(item.item.id.clone(), item);
        line.home.changed();
    }

    /// Removes the requests of a session, or one of them.
    pub(crate) fn clear(&self, line: &Line, session_id: &str, request_id: Option<&str>) {
        lock(&self.0).retain(|_, item| {
            item.item.session_id.as_deref() != Some(session_id)
                || request_id.is_some_and(|id| item.item.request_id.as_deref() != Some(id))
        });
        line.home.changed();
    }

    pub(crate) fn explain(&self, line: &Line, session_id: &str, call_id: &str, text: &str) {
        for item in lock(&self.0).values_mut() {
            if item.item.session_id.as_deref() == Some(session_id)
                && item.call_id.as_deref() == Some(call_id)
            {
                item.item.explanation = Some(head(text, 200));
            }
        }
        line.home.changed();
    }

    /// Moves the requests of a session to another line.
    pub(crate) fn transfer(&self, session_id: &str, line_id: &str) {
        let mut items = lock(&self.0);
        let moved: Vec<_> = items
            .values()
            .filter(|item| item.item.session_id.as_deref() == Some(session_id))
            .cloned()
            .collect();
        for mut item in moved {
            items.shift_remove(&item.item.id);
            let request_id = item.item.request_id.as_deref().unwrap_or_default();
            item.item.id = item_id(item.item.kind, line_id, request_id);
            item.item.line_id = line_id.to_owned();
            items.insert(item.item.id.clone(), item);
        }
    }

    /// Everything that waits, newest first.
    pub fn list(&self, lines: &[Arc<Line>]) -> Vec<InboxItem> {
        let mut items: Vec<_> = lock(&self.0).values().cloned().collect();
        for line in lines {
            let book = lock(&line.book);
            let waiting = book
                .open()
                .filter(|thread| thread.waiting_on == Some(LinesWaitingOn::Person));
            items.extend(waiting.map(|thread| InboxItem {
                item: LinesInboxItem {
                    id: item_id(LinesInboxKind::Thread, &line.id, &thread.id),
                    line_id: line.id.clone(),
                    kind: LinesInboxKind::Thread,
                    title: thread.title.clone(),
                    detail: thread.description.clone(),
                    at: thread.updated_at.clone(),
                    project: None,
                    session_id: None,
                    request_id: Some(thread.id.clone()),
                    options: None,
                    task: None,
                    action: None,
                    explanation: None,
                    risks: None,
                    cwd: None,
                },
                questions: None,
                call_id: None,
            }));
        }
        items.sort_by_key(|item| {
            std::cmp::Reverse(time::parse_iso(&item.item.at).unwrap_or_default())
        });
        items
    }
}

impl LinesRuntime {
    /// Takes the person's answer to an item of the inbox.
    pub fn respond(self: &Arc<Self>, id: String, raw: Value) -> BoxFuture<'static, Result<()>> {
        let home = self.clone();
        Box::pin(async move {
            let listed = home.inbox.list(&home.lines());
            let item = listed.into_iter().find(|item| item.item.id == id);
            let item = item
                .ok_or_else(|| Error::invalid("Unknown inbox item."))?
                .item;
            let request_id = item.request_id.clone().unwrap_or_default();
            let line = home.find(&item.line_id)?;
            let response: Response = fl_base::json::from_value(raw)
                .map_err(|_| Error::invalid("Invalid inbox response."))?;
            line.settle_item(&item, request_id, &response).await?;
            lock(&home.inbox.0).shift_remove(&id);
            let saving = {
                let mut book = lock(&line.book);
                book.entry(answered(&item, &response))?;
                book.save(&[LedgerKey::Journal])
            };
            home.changed();
            saving.await
        })
    }
}

impl Line {
    async fn settle_item(
        &self,
        item: &LinesInboxItem,
        request_id: String,
        response: &Response,
    ) -> Result<()> {
        let to_chat = |command| {
            self.home.options.pool.send(RoutedCommand {
                session_id: Some(self.session_id.clone()),
                command,
            })
        };
        let mut task = request(TaskOperation::Approve);
        task.project = item.project.clone();
        task.session_id = item.session_id.clone();
        match (item.kind, response) {
            (LinesInboxKind::Thread, Response::Thread { thread, reason }) if !reason.is_empty() => {
                let status = match thread {
                    ThreadAnswer::Done => LinesThreadStatus::Done,
                    ThreadAnswer::Cancelled => LinesThreadStatus::Cancelled,
                };
                let saving = lock(&self.book).close(&request_id, status, reason)?;
                saving.await
            }
            (LinesInboxKind::Ask, Response::Answers { answers }) => {
                let answer = Command::QuestionRespond {
                    id: request_id,
                    answers: answers.clone(),
                    note: None,
                    actor: None,
                    orchestrator: None,
                };
                to_chat(answer).await.map(|_| ())
            }
            (LinesInboxKind::Approval, Response::Approval { approval, feedback }) => {
                if item.project.is_some() {
                    task.approval_id = Some(request_id);
                    task.decision = Some(*approval);
                    task.feedback = feedback.clone();
                    let done = self.tasks.perform(task, &self.signal, true).await;
                    return done.map(|_| ());
                }
                let decision = match approval {
                    TaskDecision::Deny => ApprovalChoice::Deny,
                    TaskDecision::AllowOnce => ApprovalChoice::AllowOnce,
                };
                let answer = Command::ApprovalRespond {
                    id: request_id,
                    decision,
                    feedback: feedback.clone().filter(|text| !text.is_empty()),
                };
                to_chat(answer).await.map(|_| ())
            }
            (LinesInboxKind::Question, Response::Answers { answers }) => {
                task.operation = TaskOperation::Answer;
                task.question_id = Some(request_id);
                task.answers = Some(answers.clone());
                let done = self.tasks.perform(task, &self.signal, true).await;
                done.map(|_| ())
            }
            _ => Err(Error::invalid("Invalid inbox response.")),
        }
    }
}
