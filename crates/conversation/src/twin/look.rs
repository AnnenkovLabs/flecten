//! One look of Twin at the work, from the question to the way of his answer to the agent.

use std::sync::{Arc, MutexGuard};

use fl_base::time::now_iso;
use fl_base::{Abort, Error, Result, utf16};
use fl_events::difficulty::difficulty_for_twin;
use fl_ports::{Twin, TwinFailure};
use fl_proto_services::twin::{TwinDecision, TwinDelegateInput, TwinPhase, TwinVerdict};
use fl_proto_services::twin_activity::{TwinActivity, TwinActivityState};
use fl_twin_data::RevisionCheck;
use tokio::sync::oneshot;

use super::dispatch::{self, activity, message_of};
use super::driver::{Active, Inner, LOOK_EVERY, ReviewOutcome, State};
use crate::accounting::account_twin_usage;

const REMARK_LIMIT: usize = 9000;
const ERROR_LIMIT: usize = 4000;

/// What Twin is asked to judge.
pub(super) struct Look {
    pub phase: TwinPhase,
    pub directive: &'static str,
    pub result: Option<String>,
    pub generation: u64,
    /// Told once Twin started to look, or that he will not.
    pub started: Option<oneshot::Sender<()>>,
}

impl Inner {
    /// Whether Twin is on and, if so, whether he knows anything yet.
    pub async fn has_library(&self) -> Option<bool> {
        let snapshot = self.host.twin.as_ref()?.snapshot().await.ok()?;
        snapshot.enabled.then_some(!snapshot.entries.is_empty())
    }

    pub async fn look(&self, mut look: Look) -> ReviewOutcome {
        let Some((twin, signal)) = self.begin(&look).await else {
            return ReviewOutcome::Skip;
        };
        // Whoever waits goes on only after the event that says so.
        if let Some(started) = look.started.take() {
            let _ = started.send(());
        }
        let decided = self.decide(&*twin, &look, &signal).await;
        // Switched off while he looked: nothing he says goes on.
        if self.has_library().await.is_none() {
            return self.dropped(&look, decided.err());
        }
        let decision = match decided {
            Ok(Some(decision)) => decision,
            Ok(None) => return ReviewOutcome::Cancelled,
            Err(error) => {
                let Some(mut state) = self.current(&look) else {
                    return ReviewOutcome::Cancelled;
                };
                state.active = None;
                return self.failed(&state, &look, &error);
            }
        };
        let correction = {
            let Some(mut state) = self.current(&look) else {
                return ReviewOutcome::Cancelled;
            };
            // The correction starts new work, which is not a part of this look.
            state.active = None;
            match decision.verdict {
                TwinVerdict::Pass | TwinVerdict::AskUser => {
                    self.tell(&state, look.phase, decision.verdict, &decision);
                    None
                }
                TwinVerdict::Revise => {
                    let State {
                        loops, recorder, ..
                    } = &mut *state;
                    let circle = loops.observe(&RevisionCheck {
                        phase: look.phase,
                        voice: &decision.voice,
                        instructions: &decision.instructions,
                        result: look.result.as_deref(),
                        last_step: recorder.last_step(),
                    });
                    if let Some(reason) = circle {
                        let exhausted = TwinActivityState::Exhausted;
                        let activity = TwinActivity {
                            voice: reason,
                            instructions: String::new(),
                            ..said(&decision, look.phase, exhausted, state.corrections)
                        };
                        self.emit(&(self.host.session_id)(), activity);
                        return ReviewOutcome::Exhausted;
                    }
                    state.corrections += 1;
                    self.tell(&state, look.phase, decision.verdict, &decision);
                    let to_worker = look.phase != TwinPhase::Final && self.has_worker(&state);
                    Some((message_of(&decision), to_worker))
                }
            }
        };
        let Some((text, to_worker)) = correction else {
            return match decision.verdict {
                TwinVerdict::AskUser => ReviewOutcome::AskUser,
                _ => ReviewOutcome::Pass,
            };
        };
        if text.is_empty() {
            return ReviewOutcome::Revise;
        }
        let worker = self.host.send_to_worker.as_ref().filter(|_| to_worker);
        let send = worker.unwrap_or(&self.host.send_to_chat);
        let command = dispatch::correction(text, look.phase, (self.host.session_id)());
        match send(command).await {
            Ok(()) => ReviewOutcome::Revise,
            Err(error) => match self.current(&look) {
                Some(state) => self.failed(&state, &look, &error),
                None => ReviewOutcome::Cancelled,
            },
        }
    }

    /// Ends a look of a Twin that is off; what it cost still counts.
    fn dropped(&self, look: &Look, error: Option<Error>) -> ReviewOutcome {
        if let Some(failure) = error
            .as_ref()
            .and_then(|error| error.detail::<TwinFailure>())
        {
            account_twin_usage(&*self.host.ledger, &failure.usage);
        }
        let Some(mut state) = self.current(look) else {
            return ReviewOutcome::Cancelled;
        };
        state.active = None;
        let cancelled = TwinActivityState::Cancelled;
        let activity = activity(look.phase, cancelled, state.corrections);
        self.emit(&(self.host.session_id)(), activity);
        ReviewOutcome::Skip
    }

    /// The state, unless something made this look useless.
    fn current(&self, look: &Look) -> Option<MutexGuard<'_, State>> {
        let state = self.state();
        (state.generation == look.generation).then_some(state)
    }

    /// Makes this the look in progress unless Twin is off, busy or no longer needed.
    async fn begin(&self, look: &Look) -> Option<(Arc<dyn Twin>, Abort)> {
        let free = |state: &State| {
            !state.disposed && state.active.is_none() && state.generation == look.generation
        };
        let twin = self.host.twin.clone()?;
        if !free(&self.state()) || self.host.ledger.stop_reason().is_some() {
            return None;
        }
        self.has_library().await?;
        let mut state = self.state();
        if !free(&state) {
            return None;
        }
        let (signal, session_id) = (Abort::new(), (self.host.session_id)());
        let corrections = state.corrections;
        self.emit(
            &session_id,
            activity(look.phase, TwinActivityState::Running, corrections),
        );
        state.active = Some(Active {
            signal: signal.clone(),
            session_id,
            phase: look.phase,
            corrections,
        });
        Some((twin, signal))
    }

    /// The agent works on while Twin looks, so a remark about old steps is checked once more.
    async fn decide(
        &self,
        twin: &dyn Twin,
        look: &Look,
        signal: &Abort,
    ) -> Result<Option<TwinDecision>> {
        let mut remark: Option<String> = None;
        loop {
            let (steps, at) = (self.state().steps, now_iso());
            let input = self.input(look, remark.as_deref());
            let decision = twin.delegate(input, signal.clone()).await?;
            account_twin_usage(&*self.host.ledger, &decision.usage);
            let Some(mut state) = self.current(look) else {
                return Ok(None);
            };
            state.since = Some(at);
            if !decision.areas.is_empty() {
                state.areas.clone_from(&decision.areas);
            }
            let pace = decision.look_again_after.map_or(LOOK_EVERY, u64::from);
            state.next_look = state.steps + pace;
            let moved = state.steps - steps;
            if decision.verdict != TwinVerdict::Revise
                || look.phase != TwinPhase::Checkpoint
                || moved == 0
                || remark.is_some()
            {
                return Ok(Some(decision));
            }
            let said = message_of(&decision);
            remark = Some(format!(
                "The agent took {moved} more step(s) while you were looking.\n\
                 Look at them. If what bothered you is already fixed or no longer matters, pass.\n\
                 Otherwise answer again, adjusted to how things stand now. You wanted to say:\n{}",
                utf16::head(&said, REMARK_LIMIT)
            ));
        }
    }

    fn input(&self, look: &Look, remark: Option<&str>) -> TwinDelegateInput {
        let state = self.state();
        let mut directive = remark.unwrap_or(look.directive).to_owned();
        if let Some(mode) = difficulty_for_twin(state.difficulty) {
            directive.push_str("\n\n");
            directive.push_str(&mode);
        }
        let task = match state.task.as_str() {
            "" => "Current task",
            task => task,
        };
        TwinDelegateInput {
            phase: look.phase,
            user_messages: state.messages.iter().cloned().collect(),
            task: task.to_owned(),
            directive,
            result: look.result.clone(),
            chat_id: Some((self.host.session_id)()),
            since: state.since.clone(),
            areas: (!state.areas.is_empty()).then(|| state.areas.clone()),
        }
    }

    fn tell(&self, state: &State, phase: TwinPhase, verdict: TwinVerdict, decision: &TwinDecision) {
        let verdict = match verdict {
            TwinVerdict::Pass => TwinActivityState::Pass,
            TwinVerdict::Revise => TwinActivityState::Revise,
            TwinVerdict::AskUser => TwinActivityState::AskUser,
        };
        let activity = said(decision, phase, verdict, state.corrections);
        self.emit(&(self.host.session_id)(), activity);
    }

    /// Tells why a look, or the way of its correction to the agent, failed.
    fn failed(&self, state: &State, look: &Look, error: &Error) -> ReviewOutcome {
        let failure = error.detail::<TwinFailure>();
        let (outcome, shown) = if failure.is_some_and(|failure| failure.repetition) {
            (ReviewOutcome::Exhausted, TwinActivityState::Exhausted)
        } else {
            (ReviewOutcome::Error, TwinActivityState::Error)
        };
        let mut activity = activity(look.phase, shown, state.corrections);
        utf16::head(&error.message, ERROR_LIMIT).clone_into(&mut activity.voice);
        if let Some(failure) = failure {
            account_twin_usage(&*self.host.ledger, &failure.usage);
            activity.provider.clone_from(&failure.provider);
            activity.model.clone_from(&failure.model);
            activity.usage = Some(failure.usage.clone());
        }
        self.emit(&(self.host.session_id)(), activity);
        outcome
    }
}

/// Before the work takes shape: what the user corrected in this kind of work before.
pub(super) async fn prepare(inner: Arc<Inner>) {
    // An empty library has nothing to say that the task itself does not say.
    if inner.has_library().await != Some(true) {
        return;
    }
    let look = Look {
        phase: TwinPhase::Prepare,
        directive: "I have just given this task. The agent is starting on it right now.",
        result: None,
        generation: inner.state().generation,
        started: None,
    };
    inner.look(look).await;
}

fn said(
    decision: &TwinDecision,
    phase: TwinPhase,
    state: TwinActivityState,
    corrections: u32,
) -> TwinActivity {
    TwinActivity {
        emotion: decision.emotion,
        voice: decision.voice.clone(),
        instructions: decision.instructions.clone(),
        entry_ids: decision.entry_ids.clone(),
        provider: decision.provider.clone(),
        model: decision.model.clone(),
        usage: Some(decision.usage.clone()),
        ..activity(phase, state, corrections)
    }
}
