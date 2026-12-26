//! One import: reads the picked histories, asks about them and keeps what was learned.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result, utf16};
use fl_proto_services::twin::{
    TwinCandidate, TwinSample, TwinSourceId, TwinSourceStatus, TwinTraceKind, TwinTraceStatus,
    TwinTraceStep, TwinTrainingState, TwinUsage,
};
use fl_twin_data::{
    SourceDiscovery, SourceMessage, TWIN_MAX_PROFILE_ENTRIES, TrainingProgress, TwinAdditions,
    TwinState, collect_training_messages, merge_twin_additions,
};

use crate::answer::cleaned;
use crate::learn::{Commit, Learned, Lesson};
use crate::state::Project;
use crate::target::TwinTarget;
use crate::toolkit::Toolkit;
use crate::trace::{Trace, step};

/// Steps the window shows.
const TRACE_STEPS: usize = 40;
const SAMPLES: usize = 16;

const READY: &str = "Twin learned these reactions and can now represent your taste to the Worker. \
                     You can edit any trait.";
const NOTHING_NEW: &str = "No new supported user messages were found. No model request was made.";

fn is_scanned(found: &SourceDiscovery) -> bool {
    found.source.status != TwinSourceStatus::NotScanned
        && !(found.files.is_empty() && found.databases.is_empty())
}

/// Puts what was learned into the library and gives what entered it. What does not fit waits for
/// review, or fails when `needs_room`.
pub(crate) fn absorb(
    state: &mut TwinState,
    additions: &TwinAdditions,
    needs_room: bool,
) -> Result<Vec<TwinCandidate>> {
    let merged = merge_twin_additions(state, additions, TWIN_MAX_PROFILE_ENTRIES, needs_room)?;
    state.entries = merged.entries;
    state.candidates = merged.candidates;
    state.processed = merged.processed;
    Ok(merged.accepted)
}

/// Takes what one batch, or the `is_last` part of an import, taught.
fn take(
    state: &mut TwinState,
    additions: &TwinAdditions,
    usage: TwinUsage,
    is_last: bool,
) -> Result<()> {
    let accepted = absorb(state, additions, is_last)?;
    state.enabled |= !accepted.is_empty();
    state.training.usage = usage;
    if is_last {
        state.training.state = TwinTrainingState::Ready;
        state.training.message = READY.to_owned();
    }
    Ok(())
}

impl Project {
    /// Reads the picked histories and learns from them.
    pub async fn import(
        self: Arc<Self>,
        started: BoxFuture<'static, Result<()>>,
        ids: Vec<TwinSourceId>,
        target: TwinTarget,
        signal: Abort,
    ) -> Result<()> {
        started.await?;
        let selected = self.select(&ids, &signal).await?;
        let messages = self.read(selected.clone(), &signal).await?;
        if messages.is_empty() {
            return Ok(());
        }
        let Learned { additions, usage } = self.learn(&target, selected, messages, &signal).await?;
        let spent = usage.clone();
        let merged = self.change(&signal, move |state| take(state, &additions, usage, true));
        merged
            .await
            .map_err(|error| target.failure(error, spent, false))
    }

    /// The picked sources, scanned now unless they already are.
    async fn select(&self, ids: &[TwinSourceId], signal: &Abort) -> Result<Vec<SourceDiscovery>> {
        let picked = || {
            self.sources
                .iter()
                .filter(|source| ids.contains(&source.id))
        };
        let known: Vec<SourceDiscovery> = {
            let live = self.live();
            let known = live.discoveries.iter().filter(|found| is_scanned(found));
            known.cloned().collect()
        };
        let of = |id| known.iter().find(|found| found.source.id == id);
        let new = picked().filter(|source| of(source.id).is_none());
        let new = self.discover(new, signal).await?;
        let all = picked().filter_map(|source| {
            let new = || new.iter().find(|found| found.source.id == source.id);
            of(source.id).or_else(new).cloned()
        });
        let selected: Vec<SourceDiscovery> = all.collect();
        self.show_sources(&selected);
        Ok(selected)
    }

    fn show_sources(&self, found: &[SourceDiscovery]) {
        for shown in &mut self.live().discoveries {
            if let Some(found) = found.iter().find(|item| item.source.id == shown.source.id) {
                *shown = found.clone();
            }
        }
    }

    /// The words of the user in the picked sources. The state tells how many, and that there are
    /// none.
    async fn read(
        self: &Arc<Self>,
        selected: Vec<SourceDiscovery>,
        signal: &Abort,
    ) -> Result<Vec<SourceMessage>> {
        let processed = self.live().state.processed.clone();
        let secrets = self.secrets();
        let project = self.clone();
        let show = move |label: &str, sessions: usize, messages: usize, status| {
            let detail = format!("{sessions} sessions · {messages} messages");
            let id = "reading-progress";
            project.show_step(step(TwinTraceKind::Tool, id, label, Some(detail), status));
        };
        let (project, shown) = (self.clone(), show.clone());
        let progress = move |progress: TrainingProgress| {
            {
                let mut live = project.live();
                if live.samples.is_empty() {
                    live.samples = progress.samples;
                }
                live.state.training.sessions = progress.sessions as u64;
                live.state.training.messages = progress.messages as u64;
            }
            let label = format!("Reading {}", progress.source_name);
            shown(
                &label,
                progress.sessions,
                progress.messages,
                TwinTraceStatus::Running,
            );
        };
        let found = collect_training_messages(
            selected,
            processed,
            secrets.clone(),
            signal.clone(),
            Box::new(progress),
        );
        let found = found.await?;
        self.show_sources(&found.sources);
        let (sessions, count) = (found.sessions.len(), found.messages.len());
        show("Sources loaded", sessions, count, TwinTraceStatus::Done);
        signal.check()?;
        if count > 0 {
            let samples = found
                .messages
                .iter()
                .take(SAMPLES)
                .map(|message| TwinSample {
                    source_id: message.source_id,
                    session_id: message.session_id.clone(),
                    quote: utf16::head(&cleaned(&message.text, &secrets), 4000).to_owned(),
                });
            self.live().samples = samples.collect();
        }
        self.change(signal, move |state| {
            let training = &mut state.training;
            training.sessions = sessions as u64;
            training.messages = count as u64;
            if count > 0 {
                training.state = TwinTrainingState::Learning;
            } else {
                training.state = TwinTrainingState::Ready;
                training.message = NOTHING_NEW.to_owned();
            }
            Ok(())
        })
        .await?;
        Ok(found.messages)
    }

    async fn learn(
        self: &Arc<Self>,
        target: &TwinTarget,
        selected: Vec<SourceDiscovery>,
        messages: Vec<SourceMessage>,
        signal: &Abort,
    ) -> Result<Learned> {
        let current = self.clone().get().await?;
        let known = current.entries.into_iter().map(|entry| entry.candidate);
        let known = known.chain(current.candidates).collect();
        let folders = selected.into_iter().map(|found| found.source.path.into());
        let workspace = self.watch.learning(folders.collect()).await?;
        let secrets = self.secrets();
        let reads = (self.options.parts.reads)();
        let toolkit = Toolkit::new(&self.options.tools, &workspace, reads, secrets.clone());
        let project = self.clone();
        let trace: Trace = Arc::new(move |step| project.show_step(step));
        let (project, own) = (self.clone(), signal.clone());
        let commit: Commit = Box::new(move |additions, usage| {
            let (project, signal) = (project.clone(), own.clone());
            Box::pin(async move {
                let change = move |state: &mut TwinState| take(state, &additions, usage, false);
                project.change(&signal, change).await
            })
        });
        let lesson = Lesson {
            target,
            known,
            secrets: &secrets,
            toolkit: Some(&toolkit),
            trace: &trace,
            signal,
        };
        lesson.learn(messages, Some(commit)).await
    }

    fn show_step(&self, step: TwinTraceStep) {
        let trace = &mut self.live().trace;
        if let Some(shown) = trace.iter_mut().find(|shown| shown.id == step.id) {
            *shown = step;
            return;
        }
        trace.push(step);
        let extra = trace.len().saturating_sub(TRACE_STEPS);
        trace.drain(..extra);
    }
}
