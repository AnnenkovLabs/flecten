//! Commands of the user and of other chats on their way to the session that carries them out.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use fl_base::strings::trim;
use fl_base::{Error, Result, task};
use fl_events::Command;
use fl_events::command::{QueueAdd, RESUME_PROMPT, RunCommand};
use fl_events::queue::QueueItemMode;
use fl_ports::{CommandReply, Pace};
use fl_proto::actor::is_human;
use fl_proto::worker_assignment::WorkerPhase;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::core::Core;
use super::execution::{Launch, Resumes, stop};
use crate::routing::{self, LateAnswer, Reply};

/// A command that waits for the options of the roles.
pub(crate) struct Waiting {
    command: Command,
    answer: oneshot::Sender<Result<CommandReply>>,
    _arriving: Option<Arriving>,
}

/// Makes the chat look busy from the moment a run is asked for.
struct Arriving(Arc<Core>);

impl Drop for Arriving {
    fn drop(&mut self) {
        self.0.arriving.fetch_sub(1, Ordering::Release);
    }
}

/// Commands that work with the options in force. The others wait for new ones.
fn is_urgent(command: &Command) -> bool {
    match command {
        Command::Run(run) => run.summary_wake,
        Command::Stop { .. }
        | Command::Status
        | Command::ApprovalRespond { .. }
        | Command::ApprovalAllowAll { .. }
        | Command::ApprovalDenyAll { .. }
        | Command::QuestionRespond { .. }
        | Command::QuestionDismiss { .. }
        | Command::SubagentMessage { .. }
        | Command::ToolCancel { .. }
        | Command::SubagentStop { .. }
        | Command::JobsList
        | Command::JobsStop { .. }
        | Command::ContextCompact { .. } => true,
        _ => false,
    }
}

fn failed(error: Error) -> Reply {
    Box::pin(async move { Err(error) })
}

fn answered(value: Value) -> Reply {
    Box::pin(async move { Ok(CommandReply::Json(value)) })
}

impl Core {
    /// Carries out a command after everything before it. The answer comes after the events that the
    /// command caused.
    pub fn send(self: &Arc<Self>, command: Command) -> Reply {
        let arriving = matches!(command, Command::Run(_)).then(|| {
            self.arriving.fetch_add(1, Ordering::AcqRel);
            Arriving(self.clone())
        });
        let (answer, told) = oneshot::channel();
        self.mail.post(move |core| {
            core.take(Waiting {
                command,
                answer,
                _arriving: arriving,
            });
        });
        Box::pin(async move {
            told.await
                .unwrap_or_else(|_| Err(Error::internal("The chat ended.")))
        })
    }

    pub fn take(self: &Arc<Self>, waiting: Waiting) {
        if !is_urgent(&waiting.command) {
            let mut state = self.state();
            if state.configuring.is_some() {
                state.waiting.push(waiting);
                return;
            }
        }
        let Waiting {
            command, answer, ..
        } = waiting;
        let reply = self.route(command);
        let core = self.clone();
        let work = async move {
            let reply = reply.await;
            let _ = core.mail.step(|_| ()).await;
            let _ = answer.send(reply);
        };
        task::spawn("conversation command", Box::pin(work));
    }

    fn route(self: &Arc<Self>, command: Command) -> Reply {
        let (talker, worker) = (&self.talker, &self.worker);
        match command {
            Command::Status => self.status(),
            Command::Stop { .. } => self.stop(command),
            Command::ApprovalRespond { .. }
            | Command::ApprovalAllowAll { .. }
            | Command::ApprovalDenyAll { .. }
            | Command::QuestionRespond { .. }
            | Command::QuestionDismiss { .. } => {
                let idle = !self.is_worker_busy();
                let (reply, late) = routing::to_waiter(worker, talker, command, idle);
                match late {
                    Some(late) => self.pass_on(reply, late),
                    None => reply,
                }
            }
            Command::SubagentMessage { .. } => worker.send(command),
            Command::ToolCancel { ref call_id } => {
                let raw = self.state().references.raw(call_id).map(str::to_owned);
                match raw {
                    Some(call_id) => worker.send(Command::ToolCancel { call_id }),
                    // The call is one of the Worker, but nobody knows it any more.
                    None if call_id.starts_with("w_") => answered(json!({ "cancelled": false })),
                    None => talker.send(command),
                }
            }
            Command::SubagentStop { .. } | Command::JobsList | Command::JobsStop { .. } => {
                routing::shared_job(worker, talker, command)
            }
            Command::ContextCompact { .. } => routing::compact(worker, command),
            // The Worker writes the same files.
            Command::CheckpointRestore(_) if self.is_worker_busy() => {
                Box::pin(async { Err(Error::invalid("Stop the agent before restoring files.")) })
            }
            Command::CheckpointRestore(_) => self.restore_files(command),
            Command::Run(run) if run.summary_wake => self.start_talker(*run),
            Command::Run(run) => self.run(*run),
            Command::QueueAdd(message) => {
                if let Some(paths) = &message.attachments {
                    self.state().relay.note_paths(paths);
                }
                self.queue(*message)
            }
            Command::QueueSend { .. } => {
                self.state().muted = false;
                talker.send(command)
            }
            _ => talker.send(command),
        }
    }

    /// The Talker carries it out; the Worker hears of it too, for he has files in mind as well.
    fn restore_files(self: &Arc<Self>, command: Command) -> Reply {
        let reply = self.talker.send(command);
        let core = self.clone();
        Box::pin(async move {
            let reply = reply.await?;
            if let CommandReply::Json(restored) = &reply
                && let Some(text) = fl_session::restored_note(restored)
            {
                core.worker
                    .append_history(vec![fl_session::restored_message(&text)]);
            }
            Ok(reply)
        })
    }

    fn start_talker(&self, run: RunCommand) -> Reply {
        self.talker.send(Command::Run(Box::new(RunCommand {
            session_id: Some(self.parent_id.clone()),
            ..run
        })))
    }

    fn queue(&self, message: QueueAdd) -> Reply {
        if message.mode == Some(QueueItemMode::Steer) && is_human(message.actor) {
            self.state().acceptance.note_words(&message.text);
        }
        self.talker.send(Command::QueueAdd(Box::new(message)))
    }

    fn run(self: &Arc<Self>, run: RunCommand) -> Reply {
        let goes_on = run.resumed || run.continuation || trim(&run.prompt) == RESUME_PROMPT;
        let is_busy = self.is_worker_busy();
        let takes_up = {
            let mut state = self.state();
            state.muted = false;
            if let Some(paths) = &run.attachments {
                state.relay.note_paths(paths);
            }
            if run.reasoning.is_some() {
                state.run.pending_reasoning = run.reasoning;
            }
            if let Some(difficulty) = run.difficulty {
                state.run.difficulty = difficulty;
            }
            !run.internal
                && goes_on
                && !is_busy
                && !state.rolling_back
                && state.acceptance.is_unfinished()
        };
        if takes_up {
            return self.take_up_work(run.resumed);
        }
        if !run.internal && !run.resumed && !run.continuation && is_human(run.actor) {
            self.state().acceptance.note_words(&run.prompt);
        }
        // The reasoning is for the Worker; the Talker has his own.
        let run = RunCommand {
            reasoning: None,
            ..run
        };
        if !self.talker.is_busy() {
            return self.start_talker(run);
        }
        // A queued text counts as words of a person, so a run of the program never becomes one.
        if run.internal {
            return failed(Error::invalid("The chat is busy."));
        }
        self.queue(QueueAdd {
            text: run.prompt,
            mode: Some(QueueItemMode::Steer),
            actor: run.actor,
            orchestrator: run.orchestrator,
            voice_share: run.voice_share,
            surface: run.surface,
            attachments: run.attachments,
            attachment_snapshot: run.attachment_snapshot,
            contexts: run.contexts,
            inline_images: run.inline_images,
            id: run.client_id,
        })
    }

    /// The Worker goes on with the unfinished assignment, without the Talker.
    fn take_up_work(self: &Arc<Self>, interrupted: bool) -> Reply {
        let task = match self.resume_task() {
            Ok(task) => task,
            Err(error) => return failed(error),
        };
        let resumes = if interrupted {
            Resumes::Interrupted
        } else {
            Resumes::Continued
        };
        self.launch(Launch {
            task,
            resumes: Some(resumes),
            pace: Some(Pace::default()),
            ..Launch::default()
        });
        let settled = self.state().run.settled.clone();
        let core = self.clone();
        Box::pin(async move {
            if let Some(settled) = settled {
                settled.await;
            }
            let result = core.mail.step(|core| core.state().run.result.clone());
            Ok(match result.await? {
                Some(result) => CommandReply::Run(Box::new(result)),
                None => CommandReply::Json(Value::Null),
            })
        })
    }

    fn stop(&self, command: Command) -> Reply {
        self.end_run();
        let phase = self.state().acceptance.phase();
        if phase != Some(WorkerPhase::Accepted) {
            self.enter(WorkerPhase::Stopped);
        }
        let Command::Stop { mode, worker_only } = command else {
            return failed(Error::internal("This command stops nothing."));
        };
        if worker_only {
            return self.worker.send(stop(mode));
        }
        self.state().muted = true;
        if let Some(twin) = &self.twin {
            twin.stop();
        }
        let (talker, worker) = (self.talker.send(stop(mode)), self.worker.send(stop(mode)));
        routing::to_both(talker, worker)
    }

    fn status(&self) -> Reply {
        let chat = self.talker.send(Command::Status);
        let worker = self.worker_status();
        let budget = serde_json::to_value(self.ledger.view());
        let looks = self.twin.as_ref().is_some_and(|twin| twin.is_busy());
        Box::pin(async move {
            let mut status = chat.await?.into_json()?;
            if let Value::Object(status) = &mut status {
                status.insert("worker".to_owned(), worker?);
                status.insert("taskBudget".to_owned(), budget?);
                status.insert("twin".to_owned(), json!({ "running": looks }));
            }
            Ok(CommandReply::Json(status))
        })
    }

    /// The Worker who asked is idle, so the Talker gets the answer as words of who gave it.
    fn pass_on(self: &Arc<Self>, reply: Reply, late: LateAnswer) -> Reply {
        let core = self.clone();
        Box::pin(async move {
            let reply = reply.await?;
            // Without a resolution somebody else answered before.
            if matches!(&reply, CommandReply::Json(taken) if !taken.is_null()) {
                let run = core.send(Command::Run(Box::new(RunCommand {
                    prompt: late.prompt,
                    session_id: Some(core.parent_id.clone()),
                    actor: late.actor,
                    orchestrator: late.orchestrator,
                    ..RunCommand::default()
                })));
                let work = async move {
                    if let Err(error) = run.await {
                        core.report(&error);
                    }
                };
                task::spawn("late answer", Box::pin(work));
            }
            Ok(reply)
        })
    }
}
