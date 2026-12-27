//! Follows one chat for Twin: when he looks, what he gets, and where his words go.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::strings::trim;
use fl_base::{Abort, BoxFuture, Result, task, utf16};
use fl_events::event::{MessageOrigin, RunRole};
use fl_events::{Command, Event, EventKind, RunResult, RunStopReason};
use fl_ports::{RunBudget, Twin, TwinFailure};
use fl_proto::actor::is_human;
use fl_proto::difficulty::Difficulty;
use fl_proto_services::twin::{TwinArea, TwinEpisode, TwinPhase};
use fl_proto_services::twin_activity::{TwinActivity, TwinActivityState};
use fl_twin_data::{TwinRevisionLoopGuard, is_control_tool};
use tokio::sync::oneshot;

use super::dispatch::{activity, is_passive, result_text};
use super::look::{Look, prepare};
use super::recorder::Recorder;
use crate::accounting::account_twin_usage;

/// Steps of real work between two looks, unless Twin asked for another pace.
pub(super) const LOOK_EVERY: u64 = 6;
const MESSAGES: usize = 16;
const TEXT_LIMIT: usize = 16_000;
const RESULT_LIMIT: usize = 24_000;

/// Sends a command to a session and waits for its answer.
pub type SendCommand = Arc<dyn Fn(Command) -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// The chat that Twin follows.
pub struct TwinHost {
    pub twin: Option<Arc<dyn Twin>>,
    pub session_id: Arc<dyn Fn() -> String + Send + Sync>,
    pub ledger: Arc<dyn RunBudget>,
    /// Passes an event on. It is called under a lock, so it must not call the driver back.
    pub emit: Arc<dyn Fn(Event) + Send + Sync>,
    pub send_to_chat: SendCommand,
    /// Set for a chat with a Worker.
    pub send_to_worker: Option<SendCommand>,
    /// Whether the Worker has work, also between its runs.
    pub is_worker_running: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    /// Told how the look at a finished run of the chat ended.
    pub on_main_final: Option<Arc<dyn Fn(RunResult, ReviewOutcome) + Send + Sync>>,
}

/// How a look ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewOutcome {
    Pass,
    /// Twin did not look.
    Skip,
    /// The corrections went in circles.
    Exhausted,
    Error,
    Cancelled,
    /// Twin sent a correction.
    Revise,
    /// Only the user can decide.
    AskUser,
}

/// Follows one chat for Twin.
#[derive(Clone)]
pub struct TwinDriver(Arc<Inner>);

pub(super) struct Inner {
    pub host: TwinHost,
    state: Mutex<State>,
}

#[derive(Default)]
pub(super) struct State {
    pub disposed: bool,
    pub recorder: Recorder,
    pub loops: TwinRevisionLoopGuard,
    /// The last words of the user.
    pub messages: VecDeque<String>,
    pub task: String,
    pub difficulty: Difficulty,
    pub areas: Vec<TwinArea>,
    /// When Twin looked last.
    pub since: Option<String>,
    pub steps: u64,
    pub next_look: u64,
    pub corrections: u32,
    /// Grows with everything that makes a look in progress useless.
    pub generation: u64,
    pub main: Side,
    pub worker: Side,
    /// What the Worker said at the end of its last run.
    pub last_worker_reply: String,
    pub main_internal: bool,
    pub main_used_worker: bool,
    pub active: Option<Active>,
}

/// One of the two sessions.
#[derive(Default)]
pub(super) struct Side {
    running: bool,
    /// Its last answer in the current run.
    reply: String,
}

pub(super) struct Active {
    pub signal: Abort,
    pub session_id: String,
    pub phase: TwinPhase,
    pub corrections: u32,
}

/// What a person typed into this chat, as opposed to the words of Twin or of the program.
fn words_of(event: &Event) -> Option<&str> {
    match &event.kind {
        EventKind::SteerApplied(applied) => is_human(applied.actor).then_some(&*applied.text),
        EventKind::SessionStarted(started) => {
            let by_program = started.internal == Some(true)
                // A task of a line is written by its agent.
                || matches!(started.origin, Some(MessageOrigin::Line(_)))
                || started.resumed == Some(true)
                || started.continuation == Some(true)
                || started.role == Some(RunRole::Worker);
            (!by_program && is_human(started.actor)).then_some(&*started.prompt)
        }
        _ => None,
    }
}

impl TwinDriver {
    /// `history` is the journal of a reopened chat.
    pub fn new(host: TwinHost, history: &[Event]) -> Self {
        let session_id = (host.session_id)();
        let mut state = State {
            next_look: LOOK_EVERY,
            ..State::default()
        };
        for event in history {
            state.replay(event, &session_id);
        }
        Self(Arc::new(Inner {
            host,
            state: Mutex::new(state),
        }))
    }

    /// Takes in an event of the chat.
    pub fn note(&self, event: &Event) {
        let inner = &self.0;
        let mut state = inner.state();
        if state.disposed || inner.host.twin.is_none() {
            return;
        }
        state.note_difficulty(event);
        let Some(words) = words_of(event) else {
            match &event.kind {
                EventKind::WorkerEvent { event } => inner.follow(&mut state, &event.kind, true),
                kind => inner.follow(&mut state, kind, false),
            }
            return;
        };
        state.remember(words);
        let closed = state.recorder.human(&(inner.host.session_id)(), words);
        inner.learn(closed);
        let is_run = matches!(event.kind, EventKind::SessionStarted(_));
        if is_run {
            state.main_internal = false;
            state.main_used_worker = false;
        }
        if inner.has_worker(&state) {
            return;
        }
        inner.end_look(&mut state, true);
        state.loops.reset();
        if is_run {
            state.corrections = 0;
            state.main.reply.clear();
            state.worker.reply.clear();
            state.last_worker_reply.clear();
            task::spawn("twin preparation", Box::pin(prepare(inner.clone())));
        }
    }

    /// Starts the last look at finished work of the Worker. The future ends once Twin looks or will
    /// not; nobody waits for his verdict.
    pub fn begin_worker_final(&self, result: &RunResult) -> BoxFuture<'static, ()> {
        let inner = self.0.clone();
        let (started, looking) = oneshot::channel();
        let look = {
            let mut state = inner.state();
            let reply = std::mem::take(&mut state.last_worker_reply);
            let result = result_text(&result.summary, &reply);
            inner.final_look(&mut state, &result, Some(started))
        };
        task::spawn(
            "twin review",
            Box::pin(async move {
                inner.look(look).await;
            }),
        );
        Box::pin(async move {
            let _ = looking.await;
        })
    }

    /// Whether Twin will judge the final result, so nobody else has to.
    pub fn reviews(&self) -> BoxFuture<'static, bool> {
        let inner = self.0.clone();
        Box::pin(async move { !inner.state().disposed && inner.has_library().await.is_some() })
    }

    /// Whether Twin looks at the work now.
    pub fn is_busy(&self) -> bool {
        self.0.state().active.is_some()
    }

    /// Ends a look in progress.
    pub fn stop(&self) {
        self.0.end_look(&mut self.0.state(), true);
    }

    /// Ends everything and frees what Twin keeps for the chat.
    pub fn dispose(&self) {
        let inner = &self.0;
        {
            let mut state = inner.state();
            state.disposed = true;
            inner.end_look(&mut state, false);
        }
        if let Some(twin) = &inner.host.twin {
            let release = twin.release(&(inner.host.session_id)());
            let work = async move {
                let _ = release.await;
            };
            task::spawn("twin release", Box::pin(work));
        }
    }
}

impl State {
    fn note_difficulty(&mut self, event: &Event) {
        let kind = match &event.kind {
            EventKind::WorkerEvent { event } => &event.kind,
            kind => kind,
        };
        if let EventKind::SessionStarted(started) = kind
            && let Some(difficulty) = started.difficulty
        {
            self.difficulty = difficulty;
        }
    }

    fn remember(&mut self, words: &str) {
        let words = utf16::head(words, TEXT_LIMIT);
        if self.messages.len() == MESSAGES {
            self.messages.pop_front();
        }
        self.messages.push_back(words.to_owned());
        words.clone_into(&mut self.task);
    }

    /// Learns again what a live chat would know. Its episodes were taken in when they happened.
    fn replay(&mut self, event: &Event, session_id: &str) {
        self.note_difficulty(event);
        if let Some(words) = words_of(event) {
            self.remember(words);
            self.recorder.human(session_id, words);
            return;
        }
        let kind = match &event.kind {
            EventKind::WorkerEvent { event } => &event.kind,
            kind => kind,
        };
        match kind {
            EventKind::ToolFinished { call, result } if !is_control_tool(&call.name) => {
                self.recorder.step(&call.name, &call.args, result.ok);
            }
            EventKind::MessageFinished(message) if !trim(&message.text).is_empty() => {
                self.recorder.reply(&message.text);
            }
            EventKind::SessionFinished { .. } => {
                self.recorder.finish();
            }
            _ => {}
        }
    }

    fn side(&mut self, of_worker: bool) -> &mut Side {
        if of_worker {
            &mut self.worker
        } else {
            &mut self.main
        }
    }
}

impl Inner {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn has_worker(&self, state: &State) -> bool {
        let running = self.host.is_worker_running.as_ref();
        state.worker.running || running.is_some_and(|running| running())
    }

    pub fn emit(&self, session_id: &str, activity: TwinActivity) {
        let activity = Box::new(activity);
        (self.host.emit)(Event::new(session_id, EventKind::TwinActivity { activity }));
    }

    /// Makes a look in progress useless and stops it.
    fn end_look(&self, state: &mut State, tell: bool) {
        state.generation += 1;
        let Some(active) = state.active.take() else {
            return;
        };
        active.signal.cancel();
        if tell && !state.disposed {
            let cancelled = TwinActivityState::Cancelled;
            let activity = activity(active.phase, cancelled, active.corrections);
            self.emit(&active.session_id, activity);
        }
    }

    fn learn(self: &Arc<Self>, episodes: Vec<TwinEpisode>) {
        // A spent budget buys no lesson; the words stay in the journal for an import.
        let is_spent = self.host.ledger.stop_reason().is_some();
        let Some(twin) = self.host.twin.as_ref().filter(|_| !is_spent) else {
            return;
        };
        for episode in episodes {
            let (inner, lesson) = (self.clone(), twin.observe(episode, None));
            let work = async move {
                let usage = match lesson.await {
                    Ok(lesson) => lesson.map(|lesson| lesson.usage),
                    Err(error) => {
                        let failure = error.detail::<TwinFailure>();
                        failure.map(|failure| failure.usage.clone())
                    }
                };
                if let Some(usage) = usage
                    && !inner.state().disposed
                {
                    account_twin_usage(&*inner.host.ledger, &usage);
                }
            };
            task::spawn("twin lesson", Box::pin(work));
        }
    }

    fn follow(self: &Arc<Self>, state: &mut State, event: &EventKind, of_worker: bool) {
        match event {
            EventKind::SessionStarted(started) => {
                state.side(of_worker).reply.clear();
                if of_worker {
                    state.worker.running = true;
                } else {
                    state.main_internal = started.internal == Some(true);
                    state.main_used_worker = false;
                }
            }
            EventKind::ToolStarted { call, .. } => {
                state.main_used_worker |= !of_worker && call.name == "worker";
            }
            EventKind::QuestionRequested { question } => state.recorder.asked(question),
            EventKind::QuestionResolved { resolution } => {
                let session_id = (self.host.session_id)();
                self.learn(state.recorder.answered(&session_id, resolution));
            }
            EventKind::ToolFinished { call, result } => {
                state.main_used_worker |= !of_worker && call.name == "worker";
                if is_control_tool(&call.name) {
                    return;
                }
                state.recorder.step(&call.name, &call.args, result.ok);
                if is_passive(&call.name) {
                    return;
                }
                state.steps += 1;
                if state.steps >= state.next_look && state.active.is_none() {
                    state.next_look = state.steps + LOOK_EVERY;
                    let look = Look {
                        phase: TwinPhase::Checkpoint,
                        directive: "Work is under way.",
                        result: None,
                        generation: state.generation,
                        started: None,
                    };
                    let inner = self.clone();
                    let work = async move {
                        inner.look(look).await;
                    };
                    task::spawn("twin checkpoint", Box::pin(work));
                }
            }
            EventKind::MessageFinished(message) if !trim(&message.text).is_empty() => {
                state.side(of_worker).reply.clone_from(&message.text);
                state.recorder.reply(&message.text);
            }
            EventKind::RunInterrupted { .. } => {
                if of_worker {
                    state.worker.running = false;
                }
                self.end_look(state, true);
            }
            EventKind::SessionFinished { result } => self.finished(state, result, of_worker),
            _ => {}
        }
    }

    fn finished(self: &Arc<Self>, state: &mut State, result: &RunResult, of_worker: bool) {
        let reply = std::mem::take(&mut state.side(of_worker).reply);
        if of_worker {
            state.worker.running = false;
            state.last_worker_reply.clone_from(&reply);
        }
        let waits =
            !of_worker && (self.has_worker(state) || state.main_used_worker || state.main_internal);
        if !waits {
            self.learn(state.recorder.finish());
        }
        match result.stop_reason {
            RunStopReason::Stopped | RunStopReason::Error | RunStopReason::Budget => {
                self.end_look(state, true);
            }
            // A result of the Worker goes through acceptance first, then `begin_worker_final`.
            RunStopReason::Done | RunStopReason::End if !of_worker && !waits => {
                let text = result_text(&result.summary, &reply);
                let look = self.final_look(state, &text, None);
                let (inner, result) = (self.clone(), result.clone());
                let work = async move {
                    let outcome = inner.look(look).await;
                    if let Some(told) = &inner.host.on_main_final {
                        told(result, outcome);
                    }
                };
                task::spawn("twin review", Box::pin(work));
            }
            _ => {}
        }
    }

    fn final_look(
        &self,
        state: &mut State,
        result: &str,
        started: Option<oneshot::Sender<()>>,
    ) -> Look {
        self.end_look(state, true);
        Look {
            phase: TwinPhase::Final,
            directive: "The agent says it is done. Check the result itself.",
            result: Some(utf16::head(result, RESULT_LIMIT).to_owned()),
            generation: state.generation,
            started,
        }
    }
}
