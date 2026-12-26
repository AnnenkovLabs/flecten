//! Runs of the Worker on one assignment, from the start to the result. A restart replaces the run
//! without renewing the time of the assignment.

use std::sync::Arc;

use fl_base::{Abort, Error, Result, task};
use fl_events::command::{RunCommand, StopMode};
use fl_events::{Command, RunResult, RunStopReason};
use fl_ports::{ClockView, CommandReply, Pace};
use fl_proto::worker_assignment::WorkerPhase;
use futures_util::FutureExt;
use serde_json::{Map, Value, json};

use super::core::Core;
use crate::worker::attachments::Attached;
use crate::worker::notices::{Halt, Notice};
use crate::worker::run::{halt_text, is_failure, is_finished, result_notice};

/// How a run goes on from earlier work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resumes {
    /// After an interruption.
    Interrupted,
    /// The user asked to go on.
    Continued,
}

/// A run of the Worker.
#[derive(Default)]
pub(crate) struct Launch {
    pub task: String,
    pub resumes: Option<Resumes>,
    pub attached: Attached,
    /// `None` keeps the clock and the reasoning of the task, as a restart does.
    pub pace: Option<Pace>,
}

/// Stops the Worker with everything he started.
pub(crate) fn stop(mode: Option<StopMode>) -> Command {
    Command::Stop {
        mode,
        worker_only: false,
    }
}

impl Core {
    /// Starts the Worker. `settled` of the run then ends with it, also when another replaced it.
    pub fn launch(self: &Arc<Self>, launch: Launch) {
        let (epoch, reasoning, difficulty) = {
            let mut state = self.state();
            if let Some(pace) = launch.pace {
                let roles = state.roles.clone();
                state.run.set_pace(pace, &roles.worker);
            }
            state.notices.start();
            let epoch = state.run.begin();
            (epoch, state.run.reasoning, state.run.difficulty)
        };
        self.watchdog.start();
        let reply = self.worker.send(Command::Run(Box::new(RunCommand {
            prompt: launch.task,
            session_id: Some(self.worker_id.clone()),
            difficulty: Some(difficulty),
            reasoning,
            resumed: launch.resumes == Some(Resumes::Interrupted),
            continuation: launch.resumes == Some(Resumes::Continued),
            attachments: launch.attached.paths,
            attachment_snapshot: launch.attached.snapshot,
            ..RunCommand::default()
        })));
        let core = self.clone();
        let work = async move {
            let reply = reply.await;
            let result = core.mail.step(move |core| core.review(epoch, reply)).await;
            let Ok(Some(result)) = result else {
                return;
            };
            // Twin starts to look, but nobody waits for him: his remark comes as words of the user.
            if let Some(twin) = &core.twin {
                twin.begin_worker_final(&result).await;
            }
            let close = core.mail.step(move |core| core.close(epoch, result, true));
            let _ = close.await;
        };
        let work = task::spawn("worker run", Box::pin(work));
        let settled = async move {
            let _ = work.await;
        };
        self.state().run.settled = Some(settled.boxed().shared());
    }

    /// Checks the end of a run. Gives the result when the work is done as far as it shows.
    fn review(self: &Arc<Self>, epoch: u64, reply: Result<CommandReply>) -> Option<RunResult> {
        if !self.state().run.is_current(epoch) {
            return None;
        }
        let ended = reply.map(CommandReply::into_run).and_then(|result| {
            result.ok_or_else(|| Error::internal("The Worker ended without a result."))
        });
        let result = match ended {
            Ok(result) => result,
            Err(error) => {
                self.enter(WorkerPhase::Error);
                self.end_execution();
                self.report(&error);
                return None;
            }
        };
        let is_open = {
            let mut state = self.state();
            let failed = result.stop_reason == RunStopReason::End
                && state.run.last_turn.as_deref().is_some_and(is_failure);
            state.acceptance.review(&result, failed);
            failed || !is_finished(&result) || state.acceptance.has_open_criteria()
        };
        self.tell_acceptance();
        if is_open {
            self.close(epoch, result, false);
            return None;
        }
        Some(result)
    }

    /// Gives the result to the chat and ends the execution.
    fn close(self: &Arc<Self>, epoch: u64, mut result: RunResult, pass: bool) {
        let phase = {
            let state = self.state();
            if !state.run.is_current(epoch) {
                return;
            }
            result.pass = pass && !state.acceptance.has_open_criteria();
            match result.stop_reason {
                RunStopReason::Error => WorkerPhase::Error,
                RunStopReason::Stopped => WorkerPhase::Stopped,
                _ if result.pass && is_finished(&result) => WorkerPhase::Accepted,
                _ => WorkerPhase::Unconfirmed,
            }
        };
        self.enter(phase);
        let (notice, text) = {
            let mut state = self.state();
            let partial = state.recovery.partial();
            let acceptance = state.acceptance.markdown();
            let notice = result_notice(&result, &acceptance, partial, &self.worker_id);
            let text = halt_text(&result, partial);
            state.notices.clear();
            state.run.result = Some(result.clone());
            (notice, text)
        };
        self.end_execution();
        if is_finished(&result) {
            self.state().notices.put(Notice::Result, notice);
            self.schedule();
        } else {
            self.halted(Halt { notice, text });
        }
    }

    fn end_execution(&self) {
        self.state().run.executing = false;
        self.watchdog.clear();
    }

    /// Changes the phase of the assignment, if there is one.
    pub fn enter(&self, phase: WorkerPhase) {
        self.state().acceptance.enter(phase);
        self.tell_acceptance();
    }

    /// The execution in force no longer counts, and nothing about it is told.
    pub fn end_run(&self) {
        {
            let mut state = self.state();
            state.run.supersede();
            state.notices.clear();
        }
        self.end_execution();
    }

    /// Opens the unfinished assignment again and gives the prompt that goes on with it.
    pub fn resume_task(&self) -> Result<String> {
        let prompt = self.state().acceptance.resume()?;
        self.tell_acceptance();
        let progress = self.state().recovery.markdown();
        Ok(format!("{prompt}\n\n{progress}"))
    }

    /// Replaces a run that goes in circles, once per task.
    pub async fn restart(
        self: &Arc<Self>,
        incident_id: String,
        message: String,
        signal: Abort,
    ) -> Result<Value> {
        let stopping = self.mail.step(move |core| {
            let peek = core.worker.peek();
            let can_restart = core.worker.is_busy()
                && peek.approvals == 0
                && peek.jobs == 0
                && core.watchdog.can_restart(&incident_id);
            let (epoch, settled) = {
                let mut state = core.state();
                if state.run.restarted || !state.run.executing || !can_restart {
                    return Err(Error::invalid("No restartable Worker loop"));
                }
                state.run.restarted = true;
                state.notices.clear();
                (state.run.supersede(), state.run.settled.clone())
            };
            core.watchdog.clear();
            Ok((
                epoch,
                settled,
                core.worker.send(stop(Some(StopMode::Force))),
            ))
        });
        let (epoch, settled, stopped) = stopping.await??;
        stopped.await?;
        if let Some(settled) = settled {
            settled.await;
        }
        let started = self.mail.step(move |core| {
            if !core.state().run.is_current(epoch) {
                return Ok(json!({ "state": "stopped" }));
            }
            core.end_execution();
            core.enter(WorkerPhase::Stopped);
            signal.check()?;
            let clock = core.state().run.clock.clone();
            if clock.is_some_and(|clock| clock.stop_ms() == Some(0)) {
                return Err(Error::invalid("Worker deadline reached"));
            }
            core.state().acceptance.reopen(&message);
            core.tell_acceptance();
            core.launch(Launch {
                task: core.resume_task()?,
                resumes: Some(Resumes::Interrupted),
                ..Launch::default()
            });
            Ok(json!({ "workerId": core.worker_id, "state": "running" }))
        });
        started.await?
    }

    /// What the Talker and the user see of the Worker.
    pub fn worker_status(&self) -> Result<Value> {
        let peek = serde_json::to_value(self.worker.peek())?;
        let mut status = match peek {
            Value::Object(status) => status,
            _ => Map::new(),
        };
        status.insert("running".to_owned(), self.is_worker_busy().into());
        let state = self.state();
        let run = &state.run;
        let clock = run.clock.as_ref().filter(|_| run.executing);
        let parts = [
            ("result", run.result.as_ref().map(serde_json::to_value)),
            (
                "acceptance",
                state.acceptance.state().map(serde_json::to_value),
            ),
            ("recovery", Some(Ok(state.recovery.view()))),
            ("watchdog", Some(serde_json::to_value(self.watchdog.view()))),
            (
                "checkpointId",
                state.checkpoint.as_ref().map(serde_json::to_value),
            ),
            ("time", clock.map(|clock| Ok(time_json(clock.view())))),
            ("taskBudget", Some(serde_json::to_value(self.ledger.view()))),
        ];
        for (name, value) in parts {
            if let Some(value) = value {
                status.insert(name.to_owned(), value?);
            }
        }
        Ok(Value::Object(status))
    }
}

fn time_json(view: ClockView) -> Value {
    let mut time = json!({ "mode": view.mode, "elapsedMs": view.elapsed_ms });
    for (name, ms) in [("leftMs", view.left_ms), ("overMs", view.over_ms)] {
        if let Some(ms) = ms {
            time[name] = ms.into();
        }
    }
    time
}
