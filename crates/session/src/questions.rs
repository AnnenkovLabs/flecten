//! Questions of the model that wait for the user.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::strings::trim;
use fl_base::time::now_ms;
use fl_base::{Abort, BoxFuture, Result};
use fl_events::{Event, EventKind};
use fl_ports::{OnDrop, QuestionGate};
use fl_proto::question::{
    PendingQuestion, QuestionAnswer, QuestionPrompt, QuestionResolution, QuestionStatus,
};
use tokio::sync::oneshot;

use crate::Emit;

/// How many answered requests a state snapshot still shows.
pub(crate) const KEPT_RESOLUTIONS: usize = 100;

/// Holds every question until the user answers or dismisses it or the run stops. A background
/// question lets the run go on and outlives it.
#[derive(Clone)]
pub struct QuestionWaiters(Arc<Inner>);

struct Inner {
    emit: Emit,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    waiting: Vec<Waiter>,
    resolved: Vec<QuestionResolution>,
}

struct Waiter {
    session_id: String,
    question: PendingQuestion,
    /// The call that waits; a background question has none.
    done: Option<oneshot::Sender<QuestionResolution>>,
    watch: OnDrop,
}

impl QuestionWaiters {
    /// `emit` gets `question.requested` and `question.resolved`.
    pub fn new(emit: Emit) -> Self {
        Self(Arc::new(Inner {
            emit,
            state: Mutex::default(),
        }))
    }

    /// The gate through which the tools of a session ask.
    pub fn gate(&self, session_id: &str) -> Arc<dyn QuestionGate> {
        Arc::new(Gate {
            waiters: self.clone(),
            session_id: session_id.to_owned(),
        })
    }

    /// A question that waits.
    pub fn get(&self, id: &str) -> Option<PendingQuestion> {
        let state = self.state();
        let waiter = state.waiting.iter().find(|waiter| waiter.question.id == id);
        waiter.map(|waiter| waiter.question.clone())
    }

    /// Hands over the answers; `None` when the question no longer waits.
    pub fn respond(
        &self,
        id: &str,
        answers: Vec<QuestionAnswer>,
        note: Option<&str>,
    ) -> Option<QuestionResolution> {
        self.finish(id, QuestionStatus::Answered, answers, note)
    }

    /// Closes a question without an answer; `None` when it no longer waits.
    pub fn dismiss(&self, id: &str, note: Option<&str>) -> Option<QuestionResolution> {
        self.finish(id, QuestionStatus::Dismissed, Vec::new(), note)
    }

    /// Questions that wait, oldest first.
    pub fn pending(&self) -> Vec<PendingQuestion> {
        let state = self.state();
        state
            .waiting
            .iter()
            .map(|waiter| waiter.question.clone())
            .collect()
    }

    /// Ids of the questions a tool call waits for.
    pub fn blocking_ids(&self) -> Vec<String> {
        let mut pending = self.pending();
        pending.retain(|question| question.background != Some(true));
        pending.into_iter().map(|question| question.id).collect()
    }

    /// The last answered questions.
    pub fn resolutions(&self) -> Vec<QuestionResolution> {
        self.state().resolved.clone()
    }

    /// Ends every waiting question as aborted.
    pub fn dispose(&self) {
        let waiting = std::mem::take(&mut self.state().waiting);
        for waiter in waiting {
            let id = waiter.question.id.clone();
            self.settle(
                waiter,
                resolution(&id, QuestionStatus::Aborted, Vec::new(), None),
            );
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn finish(
        &self,
        id: &str,
        status: QuestionStatus,
        answers: Vec<QuestionAnswer>,
        note: Option<&str>,
    ) -> Option<QuestionResolution> {
        let waiter = {
            let mut state = self.state();
            let at = state
                .waiting
                .iter()
                .position(|waiter| waiter.question.id == id)?;
            state.waiting.remove(at)
        };
        let result = resolution(id, status, answers, note);
        self.settle(waiter, result.clone());
        Some(result)
    }

    fn settle(&self, waiter: Waiter, result: QuestionResolution) {
        drop(waiter.watch);
        {
            let mut state = self.state();
            state.resolved.push(result.clone());
            if state.resolved.len() > KEPT_RESOLUTIONS {
                state.resolved.remove(0);
            }
        }
        (self.0.emit)(Event::new(
            &waiter.session_id,
            EventKind::QuestionResolved {
                resolution: result.clone(),
            },
        ));
        if let Some(done) = waiter.done {
            let _ = done.send(result);
        }
    }

    /// Shows the question. A question with the id of one that waits takes its place.
    fn post(&self, waiter: Waiter) {
        let session_id = waiter.session_id.clone();
        let question = waiter.question.clone();
        let replaced = {
            let mut state = self.state();
            let same = state
                .waiting
                .iter()
                .position(|other| other.question.id == question.id);
            match same {
                Some(at) => Some(std::mem::replace(&mut state.waiting[at], waiter)),
                None => {
                    state.waiting.push(waiter);
                    None
                }
            }
        };
        drop(replaced);
        (self.0.emit)(Event::new(
            &session_id,
            EventKind::QuestionRequested { question },
        ));
    }
}

fn resolution(
    id: &str,
    status: QuestionStatus,
    answers: Vec<QuestionAnswer>,
    note: Option<&str>,
) -> QuestionResolution {
    QuestionResolution {
        id: id.to_owned(),
        status,
        answers,
        note: note
            .map(trim)
            .filter(|note| !note.is_empty())
            .map(str::to_owned),
    }
}

fn pending(prompt: QuestionPrompt, background: bool) -> PendingQuestion {
    PendingQuestion {
        id: prompt.id,
        call_id: prompt.call_id.filter(|id| !id.is_empty()),
        actor: prompt.actor.filter(|actor| !actor.is_empty()),
        background: background.then_some(true),
        questions: prompt.questions,
        created_at: now_ms(),
    }
}

struct Gate {
    waiters: QuestionWaiters,
    session_id: String,
}

impl QuestionGate for Gate {
    fn ask(
        &self,
        prompt: QuestionPrompt,
        signal: Abort,
    ) -> BoxFuture<'static, Result<QuestionResolution>> {
        let id = prompt.id.clone();
        let aborted = resolution(&id, QuestionStatus::Aborted, Vec::new(), None);
        if signal.is_aborted() {
            return Box::pin(async move { Ok(aborted) });
        }
        let (done, answer) = oneshot::channel();
        let waiters = self.waiters.clone();
        let stopped = signal.cancelled();
        let watch = fl_base::task::spawn(
            "question",
            Box::pin(async move {
                stopped.await;
                waiters.finish(&id, QuestionStatus::Aborted, Vec::new(), None);
            }),
        );
        self.waiters.post(Waiter {
            session_id: self.session_id.clone(),
            question: pending(prompt, false),
            done: Some(done),
            watch: OnDrop::new(Box::new(move || watch.abort())),
        });
        Box::pin(async move { Ok(answer.await.unwrap_or(aborted)) })
    }

    fn ask_background(&self, prompt: QuestionPrompt) -> Option<PendingQuestion> {
        let question = pending(prompt, true);
        self.waiters.post(Waiter {
            session_id: self.session_id.clone(),
            question: question.clone(),
            done: None,
            watch: OnDrop::none(),
        });
        Some(question)
    }
}
