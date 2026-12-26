//! What the Worker was doing when it stopped, rebuilt from its events and never from what the Talker
//! says about it.

use fl_base::utf16;
use fl_events::event::ContextCompacted;
use fl_events::page_command::PageCommand;
use fl_events::{Event, EventKind, RunStopReason, ToolCall, ToolResult};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Calls and jobs shown at most.
const SHOWN: usize = 16;
const DETAIL_LIMIT: usize = 1500;
const OUTCOME_LIMIT: usize = 1200;

/// A background command, here or on another machine.
#[derive(Debug, Clone, Default, Serialize)]
struct Job {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote: Option<Value>,
}

#[derive(Debug, Clone, Default, Serialize)]
struct Page {
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    objective: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Step {
    call_id: String,
    tool: String,
    outcome: String,
}

#[derive(Debug, Clone, Serialize)]
struct StopCause {
    kind: String,
    detail: String,
}

/// The facts for going on after a stop.
#[derive(Debug, Default)]
pub(crate) struct Recovery {
    active: IndexMap<String, ToolCall>,
    uncertain: IndexMap<String, ToolCall>,
    jobs: IndexMap<String, Job>,
    page: Option<Page>,
    confirmed: Option<Step>,
    stop: Option<StopCause>,
    partial: Option<String>,
    /// Task and revision these facts belong to.
    assignment: Option<(String, u64)>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RemoteResult {
    Known { job: RemoteJob },
    Uncertain { id: String, remote: Option<Value> },
}

#[derive(Deserialize)]
struct RemoteJob {
    id: String,
    target: Value,
    argv: Vec<String>,
    state: Option<RemoteState>,
}

#[derive(Deserialize)]
struct RemoteState {
    status: String,
}

impl Recovery {
    /// The facts in the journal of a chat, whose process is gone.
    pub fn restore(events: &[Event]) -> Self {
        let mut recovery = Self::default();
        for event in events {
            match &event.kind {
                EventKind::WorkerEvent { event } => recovery.note(&event.kind),
                EventKind::WorkerAcceptance { .. } => recovery.note(&event.kind),
                _ => {}
            }
        }
        recovery.interrupted();
        recovery
    }

    /// What the Worker had to show before it stopped.
    pub fn partial(&self) -> Option<&str> {
        self.partial.as_deref()
    }

    pub fn note(&mut self, event: &EventKind) {
        match event {
            EventKind::WorkerAcceptance { acceptance } => {
                self.enter(&acceptance.task_id, acceptance.revision);
            }
            EventKind::SessionStarted(_) => self.stop = None,
            EventKind::ToolStarted { call } => {
                self.active.insert(call.id.clone(), call.clone());
            }
            EventKind::ToolFinished { call, result } => self.finished(call, result),
            EventKind::ContextCompacted(compacted) => self.compacted(compacted),
            EventKind::JobStarted { job } | EventKind::JobFinished { job, .. } => {
                let entry = Job {
                    id: job.id.clone(),
                    command: Some(job.command.clone()),
                    status: Some(job.status.as_str().to_owned()),
                    remote: None,
                };
                self.jobs.insert(entry.id.clone(), entry);
            }
            EventKind::Error(error) => self.stopped(&error.code, &error.message),
            EventKind::ProviderRetry { kind, reason, .. } => self.stopped(kind.as_str(), reason),
            EventKind::SessionFinished { result } => {
                // The error that came before says more than the end it caused.
                if result.stop_reason != RunStopReason::Error || self.stop.is_none() {
                    self.stopped(result.stop_reason.as_str(), &result.summary);
                }
                self.interrupted();
            }
            EventKind::RunInterrupted { reason, .. } => {
                self.stop = Some(StopCause {
                    kind: "interrupted".to_owned(),
                    detail: reason.clone(),
                });
                self.interrupted();
            }
            _ => {}
        }
    }

    /// A new direction or task makes what was confirmed before it old.
    fn enter(&mut self, task: &str, revision: u64) {
        let next = (task.to_owned(), revision);
        if self.assignment.as_ref() == Some(&next) {
            return;
        }
        if self
            .assignment
            .as_ref()
            .is_some_and(|(known, _)| known != task)
        {
            self.active.clear();
            self.uncertain.clear();
            self.jobs.clear();
        }
        self.partial = None;
        self.confirmed = None;
        self.page = None;
        self.assignment = Some(next);
    }

    fn stopped(&mut self, kind: &str, detail: &str) {
        self.stop = Some(StopCause {
            kind: kind.to_owned(),
            detail: utf16::head(detail, DETAIL_LIMIT).to_owned(),
        });
    }

    fn finished(&mut self, call: &ToolCall, result: &ToolResult) {
        self.active.shift_remove(&call.id);
        self.uncertain.shift_remove(&call.id);
        if let Some(data) = result
            .data
            .as_ref()
            .filter(|data| data["kind"] == "remote_job")
        {
            self.remote(data);
        }
        if !result.ok {
            return;
        }
        self.confirmed = Some(Step {
            call_id: call.id.clone(),
            tool: call.name.clone(),
            outcome: utf16::head(&result.output, OUTCOME_LIMIT).to_owned(),
        });
        if call.name != "context" {
            return;
        }
        match PageCommand::parse(call.args.clone()) {
            Ok(PageCommand::Begin(page)) => {
                self.page = Some(Page {
                    objective: Some(page.objective),
                    ..Page::default()
                });
            }
            Ok(
                PageCommand::Compact {
                    report: Some(report),
                    final_result,
                    ..
                }
                | PageCommand::Complete {
                    report,
                    final_result,
                    ..
                },
            ) => {
                if let Some(result) = final_result.or(report.result) {
                    self.partial = Some(result);
                }
            }
            _ => {}
        }
    }

    fn remote(&mut self, data: &Value) {
        let job = match RemoteResult::deserialize(data) {
            Ok(RemoteResult::Known { job }) => {
                let status = job.state.map(|state| state.status);
                Job {
                    id: job.id,
                    command: Some(utf16::head(&job.argv.join(" "), DETAIL_LIMIT).to_owned()),
                    status: Some(status.unwrap_or_else(|| "uncertain".to_owned())),
                    remote: Some(job.target),
                }
            }
            Ok(RemoteResult::Uncertain { id, remote }) => {
                let known = self.jobs.get(&id).cloned().unwrap_or_default();
                Job {
                    id,
                    status: Some("uncertain".to_owned()),
                    remote: remote.or(known.remote),
                    command: known.command,
                }
            }
            Err(_) => return,
        };
        self.jobs.insert(job.id.clone(), job);
    }

    fn compacted(&mut self, compacted: &ContextCompacted) {
        let page = self.page.get_or_insert_default();
        if compacted.page.is_some() {
            page.page = compacted.page;
        }
        if let Some(path) = compacted.path.as_ref().filter(|path| !path.is_empty()) {
            page.path = Some(path.clone());
        }
    }

    /// Nobody knows whether the calls that ran took effect.
    pub fn interrupted(&mut self) {
        self.uncertain.extend(self.active.drain(..));
    }

    /// The facts for the prompt that resumes the work.
    pub fn markdown(&self) -> String {
        let stop = self.stop.as_ref().map_or("unknown", |stop| &stop.kind);
        let step = self.confirmed.as_ref().map_or_else(
            || "none recorded".to_owned(),
            |step| format!("{} ({})", step.tool, step.call_id),
        );
        let page = self.page.as_ref();
        let number = page
            .and_then(|page| page.page)
            .map_or_else(|| "unknown".to_owned(), |page| page.to_string());
        let archive = page.and_then(|page| page.path.as_deref()).unwrap_or("none");
        let mut parts = vec![
            "# Operational recovery state".to_owned(),
            format!("Stop cause: {stop}"),
            format!("Last confirmed step: {step}"),
            format!("Page: {number}; archive: {archive}"),
        ];
        parts.extend(newest(&self.uncertain).map(|call| {
            format!(
                "Uncertain operation: {}, call ID {}. Reconcile its effects before repeating it.",
                call.name, call.id
            )
        }));
        parts.extend(newest(&self.jobs).map(|job| {
            let state = job.status.as_deref().unwrap_or("unknown");
            format!("Job handle: {}; state: {state}", job.id)
        }));
        parts.push("Inspect the recorded handles and evidence before retrying an operation. Tool success alone does not prove the task's expected outputs exist.".to_owned());
        parts.join("\n\n")
    }

    /// The facts as the `worker` tool and the app show them.
    pub fn view(&self) -> Value {
        let mut view = json!({
            "lastConfirmedStep": self.confirmed,
            "page": self.page,
            "activeCalls": calls(&self.active),
            "uncertainEffects": calls(&self.uncertain),
            "jobs": newest(&self.jobs).collect::<Vec<_>>(),
            "stopCause": self.stop,
            "partialResult": self.partial,
        });
        if let Value::Object(fields) = &mut view {
            fields.retain(|_, value| !value.is_null());
        }
        view
    }
}

fn newest<T>(items: &IndexMap<String, T>) -> impl Iterator<Item = &T> {
    items.values().skip(items.len().saturating_sub(SHOWN))
}

fn calls(calls: &IndexMap<String, ToolCall>) -> Vec<Value> {
    newest(calls)
        .map(|call| {
            let arguments = call.args.to_string();
            json!({
                "callId": call.id,
                "tool": call.name,
                "arguments": utf16::head(&arguments, DETAIL_LIMIT),
            })
        })
        .collect()
}
