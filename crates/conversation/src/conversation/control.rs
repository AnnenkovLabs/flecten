//! What the halves of a chat ask of each other through their tools.

use std::sync::Arc;

use fl_base::{Abort, Error, Result};
use fl_events::Command;
use fl_events::command::{QueueAdd, StopMode};
use fl_events::queue::QueueItemMode;
use fl_ports::{Pace, PaceMode, ToolContext};
use fl_proto::worker_assignment::{WorkerAssignment, WorkerPhase};
use fl_proto_services::lines::LinesTaskMode;
use serde_json::{Value, json};

use super::core::Core;
use super::execution::{Launch, stop};
use super::roles::Authority;
use crate::question::{self, Question};
use crate::worker::rollback;
use crate::worker::tool::{WorkerAttachment, WorkerRequest};

/// Work for the Worker: a new assignment, or the rest of the last one.
struct Order {
    pace: Pace,
    task: Option<String>,
    assignment: Option<WorkerAssignment>,
    attachments: Vec<WorkerAttachment>,
    resumes: bool,
}

fn both(context: &ToolContext) -> Abort {
    match &context.wait_signal {
        Some(wait) => Abort::any(&[context.signal.clone(), wait.clone()]),
        None => context.signal.clone(),
    }
}

impl Core {
    pub async fn control(
        self: Arc<Self>,
        request: WorkerRequest,
        context: ToolContext,
    ) -> Result<Value> {
        if self.state().disposed {
            return Err(Error::invalid("Conversation is closed"));
        }
        let by_worker = *context.session_id == *self.worker_id;
        match request {
            WorkerRequest::AskTalker {
                question,
                peek,
                limit,
            } => {
                if !by_worker {
                    return Err(Error::invalid("Only the execution Worker may ask Talker"));
                }
                let answer = self.ask_talker(question, peek, limit, &context).await?;
                return Ok(answer.into());
            }
            WorkerRequest::Criteria | WorkerRequest::Report(_) => {
                if !by_worker {
                    return Err(Error::invalid(
                        "Only the execution Worker may report acceptance evidence",
                    ));
                }
                return self.criteria(request).await;
            }
            _ if *context.session_id != *self.parent_id => {
                return Err(Error::invalid("Only Talker controls Worker"));
            }
            WorkerRequest::Status => {
                return self.mail.step(|core| core.worker_status()).await?;
            }
            _ => {}
        }
        context.signal.check()?;
        if self.state().rolling_back {
            return Err(Error::invalid("Worker rollback in progress"));
        }
        match request {
            WorkerRequest::Kill { incident_id } => {
                self.watchdog.kill(&incident_id).await?;
                Ok(json!({ "stopped": true }))
            }
            WorkerRequest::Rollback { checkpoint_id } => {
                self.roll_back(checkpoint_id, context).await
            }
            WorkerRequest::Restart {
                incident_id,
                message,
            } => self.restart(incident_id, message, both(&context)).await,
            WorkerRequest::Stop => self.stop_worker().await,
            WorkerRequest::Steer {
                message,
                attachments,
            } => self.steer(message, attachments).await,
            WorkerRequest::Resume { pace } => {
                let order = Order {
                    pace,
                    task: None,
                    assignment: None,
                    attachments: Vec::new(),
                    resumes: true,
                };
                self.assign(order, context).await
            }
            WorkerRequest::Start {
                pace,
                task,
                assignment,
                attachments,
            } => {
                let order = Order {
                    pace,
                    task,
                    assignment: assignment.map(|own| *own),
                    attachments,
                    resumes: false,
                };
                self.assign(order, context).await
            }
            // Answered above.
            WorkerRequest::Status
            | WorkerRequest::Criteria
            | WorkerRequest::Report(_)
            | WorkerRequest::AskTalker { .. } => Ok(Value::Null),
        }
    }

    async fn ask_talker(
        self: &Arc<Self>,
        question: Option<String>,
        peek: bool,
        limit: Option<usize>,
        context: &ToolContext,
    ) -> Result<String> {
        let core = Arc::downgrade(self);
        let emit = Arc::new(move |event| {
            if let Some(core) = core.upgrade() {
                core.mail.post(move |core| {
                    core.emit(event);
                });
            }
        });
        let options = self.state().roles.talker.clone();
        let input = Question {
            session_id: self.parent_id.clone(),
            worker_id: self.worker_id.clone(),
            question,
            peek,
            limit,
            history: self.talker.history(),
            options,
            budget: self.ledger.clone(),
            signal: both(context),
            emit,
        };
        question::answer(self.ask_model.clone(), input).await
    }

    async fn criteria(self: &Arc<Self>, request: WorkerRequest) -> Result<Value> {
        // Evidence may be a call that ended just now.
        self.worker.flush().await?;
        let state = self.mail.step(move |core| {
            if let WorkerRequest::Report(reports) = request {
                if reports.is_empty() {
                    core.state().acceptance.report(&reports)?;
                }
                for report in reports.chunks(1) {
                    core.state().acceptance.report(report)?;
                    core.tell_acceptance();
                }
            }
            let state = core.state().acceptance.state().cloned();
            state.map_or_else(
                || Ok(json!({ "state": "no_assignment" })),
                |state| Ok(serde_json::to_value(state)?),
            )
        });
        state.await?
    }

    async fn roll_back(self: &Arc<Self>, id: String, context: ToolContext) -> Result<Value> {
        let checkpoint = id.clone();
        let options = self.mail.step(move |core| {
            let is_busy = core.is_worker_busy() || core.worker.peek().jobs > 0;
            let mut state = core.state();
            if is_busy || !state.acceptance.is_unfinished() {
                return Err(Error::invalid("Stop unfinished work before rollback"));
            }
            if state.rolling_back || state.checkpoint.as_ref() != Some(&checkpoint) {
                return Err(Error::invalid("No matching Worker checkpoint"));
            }
            state.rolling_back = true;
            Ok(state.roles.worker.clone())
        });
        let options = options.await??;
        let result = rollback::restore(&id, &self.worker_id, &options, &context).await;
        let told = self.mail.step(move |core| {
            core.state().rolling_back = false;
            let result = result?;
            core.state().checkpoint = None;
            core.state()
                .acceptance
                .reopen("Checkpoint rollback attempted. Recheck the workspace before continuing.");
            core.tell_acceptance();
            core.enter(WorkerPhase::Stopped);
            Ok(serde_json::to_value(result)?)
        });
        told.await?
    }

    async fn stop_worker(self: &Arc<Self>) -> Result<Value> {
        let stopping = self.mail.step(|core| {
            if !core.is_worker_busy() {
                return None;
            }
            core.end_run();
            core.enter(WorkerPhase::Stopped);
            let settled = core.state().run.settled.clone();
            Some((core.worker.send(stop(Some(StopMode::Force))), settled))
        });
        let Some((reply, settled)) = stopping.await? else {
            return Ok(json!({ "stopped": false }));
        };
        let reply = reply.await?.into_json()?;
        if let Some(settled) = settled {
            settled.await;
        }
        Ok(reply)
    }

    async fn steer(
        self: &Arc<Self>,
        message: String,
        attachments: Vec<WorkerAttachment>,
    ) -> Result<Value> {
        let idle = || Error::invalid("Worker is idle; start a task explicitly");
        let attached = self.mail.step(move |core| {
            if !core.is_worker_busy() {
                return Err(idle());
            }
            let state = core.state();
            // The rights of the task do not cover words the user has not seen.
            state.authority.revoke();
            let options = &state.roles.worker;
            Ok(state.relay.resolve(attachments, &core.worker_id, options))
        });
        let attached = attached.await??.await?;
        let sent = self.mail.step(move |core| {
            if !core.is_worker_busy() {
                return Err(idle());
            }
            let text = attached.with_note(&message);
            Ok(core.steer_worker(QueueAdd {
                text,
                attachments: attached.paths,
                attachment_snapshot: attached.snapshot,
                ..QueueAdd::default()
            }))
        });
        sent.await??.await?.into_json()
    }

    /// Sends new directions into the work in progress, after which every criterion is open again.
    pub fn steer_worker(
        &self,
        message: QueueAdd,
    ) -> fl_base::BoxFuture<'static, Result<fl_ports::CommandReply>> {
        self.state().acceptance.reopen(&message.text);
        self.tell_acceptance();
        self.worker.send(Command::QueueAdd(Box::new(QueueAdd {
            mode: Some(QueueItemMode::Steer),
            ..message
        })))
    }

    async fn assign(self: &Arc<Self>, order: Order, context: ToolContext) -> Result<Value> {
        // An idle compaction is not a running task: the work waits for it.
        if !self.state().run.executing {
            self.worker.settled().await;
        }
        let stopped = both(&context);
        let source = context.permission_intent.clone();
        let (attachments, resumes) = (order.attachments, order.resumes);
        let attached = self.mail.step(move |core| {
            if core.is_worker_busy() {
                return Err(Error::invalid("Worker is already running; use steer"));
            }
            if stopped.is_aborted() {
                return Ok(None);
            }
            let mut state = core.state();
            state.muted = false;
            state.authority = Authority::new(source);
            let intent = state.authority.intent();
            core.worker.update(Box::new(move |options| {
                options.permission_intent = Some(intent)
            }));
            let options = &state.roles.worker;
            Ok(Some(state.relay.resolve(
                attachments,
                &core.worker_id,
                options,
            )))
        });
        let Some(attached) = attached.await?? else {
            return Ok(json!({ "workerId": self.worker_id, "state": "stopped" }));
        };
        let attached = attached.await?;
        context.signal.check()?;
        let started = self.mail.step(move |core| {
            let is_busy = core.is_worker_busy();
            let mode = {
                let mut state = core.state();
                if is_busy || state.rolling_back || state.disposed || state.muted {
                    return Err(Error::invalid(
                        "Worker state changed while preparing the task",
                    ));
                }
                if !resumes {
                    state.checkpoint = None;
                }
                state.delegated
            };
            let task = if resumes {
                core.resume_task()?
            } else {
                let task = order.task.as_deref();
                let task = core.state().acceptance.begin(task, order.assignment)?;
                core.tell_acceptance();
                task
            };
            // A line decides how fast its work goes; the Talker may only set the time.
            let mode = mode.map(|mode| match mode {
                LinesTaskMode::Sprint => PaceMode::Sprint,
                _ => PaceMode::Standard,
            });
            core.launch(Launch {
                task: attached.with_note(&task),
                resumes: resumes.then_some(super::execution::Resumes::Interrupted),
                attached,
                pace: Some(Pace {
                    mode: mode.or(order.pace.mode),
                    ..order.pace
                }),
            });
            let acceptance = core.state().acceptance.state().cloned();
            Ok(json!({
                "workerId": core.worker_id,
                "state": "running",
                "acceptance": acceptance,
            }))
        });
        started.await?
    }
}
