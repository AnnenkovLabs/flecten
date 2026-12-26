//! Asks the model of a run now and then how far its task is.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::time::now_ms;
use fl_base::{Abort, env, task};
use fl_events::provider::{ModelRequest, RequestPurpose};
use fl_events::{EventKind, Message, UserMessage};
use fl_ports::{ModelProvider, ModelStream, ProbeInput, Services};
use fl_proto::actor::Actor;
use fl_proto::task_progress::{
    TaskEstimate, TaskPhase, TaskProgress, TaskProgressStatus, project_task_progress,
};

use super::question::{RuntimeCounts, ask, is_cached, question};

const MIN_ACTIVE_MS: f64 = 30_000.0;
const INTERVAL_MS: f64 = 90_000.0;
const MIN_ROUNDS: u64 = 2;
const MAX_SAMPLES: u32 = 4;
const TIMEOUT: Duration = Duration::from_secs(12);
/// Below this the model could not answer beside its thinking.
const MIN_OUTPUT_TOKENS: u64 = 768;
const ANSWER_TOKENS: u64 = 256;

/// Sends a request to a provider through the model service of the modules.
pub type OpenModelStream = Arc<
    dyn Fn(Arc<dyn ModelProvider>, ModelRequest, Abort, Option<Arc<dyn Services>>) -> ModelStream
        + Send
        + Sync,
>;

#[derive(Default)]
pub(super) struct ProbeState {
    samples: u32,
    last_ms: f64,
    rounds: u64,
    pending: Option<Abort>,
    /// The prefix is no longer cached or a request failed: another question costs too much.
    pub cold: bool,
    counts: RuntimeCounts,
}

/// One small branch off an input that was already served: no tools, no retries, nothing in the
/// transcript, no text for the user.
pub struct ProgressProbe {
    open: OpenModelStream,
    state: Arc<Mutex<ProbeState>>,
}

impl ProgressProbe {
    pub fn new(open: OpenModelStream) -> Self {
        Self {
            open,
            state: Arc::default(),
        }
    }

    /// Counts an event of the run.
    pub fn note(&self, event: &EventKind) {
        let counts = &mut lock(&self.state).counts;
        match event {
            EventKind::ToolFinished { result, .. } if result.ok => counts.successes += 1,
            EventKind::ToolFinished { .. } => counts.failures += 1,
            EventKind::ProviderRetry { .. } => counts.retries += 1,
            EventKind::ContextCompacted(compacted) if compacted.page.is_some() => counts.pages += 1,
            EventKind::SubagentFinished {
                result,
                cancelled: false,
                ..
            } if result.ok => {
                counts.delegated += 1;
            }
            EventKind::SteerApplied(_) => counts.revisions += 1,
            EventKind::SessionStarted(started) if started.actor == Some(Actor::Twin) => {
                counts.revisions += 1;
            }
            _ => {}
        }
    }

    /// Drops the question in flight, because its answer would come too late.
    pub fn cancel(&self) {
        if let Some(pending) = &lock(&self.state).pending {
            pending.cancel();
        }
    }

    /// Asks after a served request when it is time to and the prefix is still cached. `accept` gets
    /// the answer unless the model is unsure.
    pub fn sample(
        &self,
        input: ProbeInput,
        progress: &TaskProgress,
        accept: Box<dyn FnOnce(TaskEstimate) + Send>,
    ) {
        let now = now_ms();
        let elapsed = project_task_progress(progress, now).elapsed_ms;
        let mut state = lock(&self.state);
        if !state.is_due(progress, elapsed) || !is_cheap(&input) {
            return;
        }
        let pending = Abort::new();
        let mut signals = vec![pending.clone(), input.signal.clone()];
        signals.extend(input.stop_signal.clone());
        let signal = Abort::any(&signals).with_timeout(TIMEOUT);
        let text = question(progress, now, elapsed, state.last_ms, &state.counts);
        let mut messages = input.request.messages.to_vec();
        messages.push(Message::User(Box::new(UserMessage {
            content: text,
            synthetic: true,
            ephemeral: true,
            ..UserMessage::default()
        })));
        let request = ModelRequest {
            messages: Arc::new(messages),
            max_tokens: ANSWER_TOKENS,
            purpose: Some(RequestPurpose::Progress),
            ..input.request.clone()
        };
        state.pending = Some(pending.clone());
        state.samples += 1;
        state.last_ms = elapsed;
        state.rounds = progress.rounds;
        drop(state);

        let (open, state) = (self.open.clone(), self.state.clone());
        let work = async move {
            let answer = ask(&open, &input, request, &signal, &state).await;
            {
                let mut state = lock(&state);
                state.pending = None;
                state.cold |= answer.is_err() && !pending.is_aborted();
            }
            if signal.is_aborted() {
                return;
            }
            if let Ok(Some((percent, confidence))) = answer {
                accept(TaskEstimate {
                    percent,
                    confidence,
                    at: now,
                });
            }
        };
        task::spawn("progress probe", Box::pin(work));
    }
}

impl ProbeState {
    fn is_due(&self, progress: &TaskProgress, elapsed: f64) -> bool {
        let after = if self.samples > 0 {
            self.last_ms + INTERVAL_MS
        } else {
            MIN_ACTIVE_MS
        };
        env::text("FLECTEN_NO_PROGRESS_PROBE").as_deref() != Some("1")
            && self.pending.is_none()
            && !self.cold
            && self.samples < MAX_SAMPLES
            && progress.status == TaskProgressStatus::Running
            && progress.phase == TaskPhase::Working
            && progress.attention.is_none()
            && elapsed >= after
            && progress.rounds >= self.rounds + MIN_ROUNDS
    }
}

/// Whether the question costs little more than its few new tokens.
fn is_cheap(input: &ProbeInput) -> bool {
    let key = input.request.prompt_cache_key.as_deref();
    !input.signal.is_aborted()
        && !input.stop_signal.as_ref().is_some_and(Abort::is_aborted)
        && is_cached(input.usage.input, input.usage.cached)
        && key.is_some_and(|key| !key.is_empty())
        && input.request.max_tokens >= MIN_OUTPUT_TOKENS
}

pub(super) fn lock(state: &Mutex<ProbeState>) -> MutexGuard<'_, ProbeState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}
