//! What every tool call of a session may use.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use fl_base::Abort;
use fl_base::env;
use fl_base::paths::resolve;
use fl_ports::{ReadTracker, SessionOptions, ToolContext};
use fl_prompt::goal::GoalState;

use crate::approvals::ApprovalWaiters;
use crate::model_profile::{EditFormat, compile_model_profile};
use crate::questions::QuestionWaiters;

/// How many sessions of one handle keep what they read.
const KEPT_READS: usize = 64;

/// The files each session of a handle has read.
pub(crate) struct SessionReads {
    make: Arc<dyn Fn() -> Arc<dyn ReadTracker> + Send + Sync>,
    kept: Mutex<VecDeque<(String, Arc<dyn ReadTracker>)>>,
}

impl SessionReads {
    pub fn new(make: Arc<dyn Fn() -> Arc<dyn ReadTracker> + Send + Sync>) -> Self {
        Self {
            make,
            kept: Mutex::default(),
        }
    }

    /// The tracker of a session, or the one its options bring.
    pub fn of(&self, session_id: &str, options: &SessionOptions) -> Arc<dyn ReadTracker> {
        if let Some(reads) = &options.reads {
            return reads.clone();
        }
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, reads)) = kept.iter().find(|(id, _)| id == session_id) {
            return reads.clone();
        }
        if kept.len() >= KEPT_READS {
            kept.pop_front();
        }
        let reads = (self.make)();
        kept.push_back((session_id.to_owned(), reads.clone()));
        reads
    }
}

/// The folder for temporary files of commands: in the state folder when the program was started
/// with one, else in the project.
fn scratch_dir(cwd: &Path, session_id: &str) -> PathBuf {
    match env::text("FLECTEN_STATE_DIR") {
        Some(state) => resolve(Path::new(&state)).join("scratch").join(session_id),
        None => cwd.join(".flecten-scratch").join(session_id),
    }
}

/// The gates and trackers that a session shares between its calls.
pub(crate) struct SharedTools<'a> {
    pub reads: Arc<dyn ReadTracker>,
    pub approvals: &'a ApprovalWaiters,
    pub questions: &'a QuestionWaiters,
}

/// What the model takes from tools: no sound when its protocol carries none.
fn tool_modalities(
    modalities: Arc<Vec<String>>,
    audio_types: Option<&[String]>,
) -> Arc<Vec<String>> {
    if !audio_types.is_some_and(<[String]>::is_empty) {
        return modalities;
    }
    let heard = modalities.iter().filter(|kind| *kind != "audio");
    Arc::new(heard.cloned().collect())
}

/// The context of the calls of a session, for the tools of a run and of a module alike.
pub(crate) fn session_tool_context(
    options: &SessionOptions,
    session_id: &str,
    signal: Abort,
    shared: SharedTools<'_>,
) -> ToolContext {
    let owner = options.approval_session_id.as_deref().unwrap_or(session_id);
    let asks = options
        .approval_timeout
        .is_none_or(|timeout| !timeout.is_zero());
    let profile = compile_model_profile(&options.model, Some(&options.provider_id));
    let journal = options.read_journal.clone().map(|read| {
        let owner = owner.to_owned();
        let read: fl_ports::ReadJournal = Arc::new(move || read(owner.clone()));
        read
    });
    ToolContext {
        modalities: options
            .modalities
            .clone()
            .map(|kinds| tool_modalities(kinds, options.audio_types.as_deref())),
        task_budget: options.task_budget.clone(),
        services: options
            .modules
            .as_ref()
            .map(|modules| modules.services(Some(session_id))),
        questions: asks.then(|| shared.questions.gate(owner)),
        approvals: options
            .inherited_approvals
            .clone()
            .or_else(|| asks.then(|| shared.approvals.gate(owner))),
        subagent_runner: options.subagent_runner.clone(),
        subagent_journal: journal,
        child_inbox: options.child_inbox.clone(),
        diagnostics: options.diagnostics.clone(),
        checkpoints: options.checkpoints.clone(),
        shell_checkpoints: options.shell_checkpoints.clone(),
        watch_terminal: options.watch_terminal.clone(),
        permissions: options.permissions.clone(),
        approval_session_id: options.approval_session_id.as_deref().map(Into::into),
        permission_actor: options.permission_actor.as_deref().map(Into::into),
        permission_intent: options.permission_intent.clone(),
        boundary: options.boundary.clone(),
        security: options.security.clone(),
        env: options.env.clone(),
        scratch_dir: Some(scratch_dir(&options.cwd, session_id).as_path().into()),
        secrets: Arc::new(
            options
                .secrets
                .as_ref()
                .map(|read| read())
                .unwrap_or_default(),
        ),
        hashline: profile.edit_format == EditFormat::Hashline,
        web_search: options.web_search.clone(),
        ..ToolContext::new(
            session_id,
            &options.cwd,
            &(options.log_dir)(session_id),
            options.limits,
            shared.reads,
            signal,
        )
    }
}

/// Which open items of the run an update left out, by their text.
pub(crate) fn omitted_todos(goal: Arc<Mutex<GoalState>>) -> fl_ports::OmittedTodos {
    Arc::new(move |kept| {
        if kept.is_empty() {
            return Vec::new();
        }
        let goal = goal.lock().unwrap_or_else(PoisonError::into_inner);
        let mut open = goal.remaining_criteria();
        open.retain(|item| !kept.contains(item));
        open
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_protocol_without_sound_makes_the_model_deaf_for_tools() {
        let kinds = Arc::new(vec!["image".to_owned(), "audio".to_owned()]);
        assert_eq!(tool_modalities(kinds.clone(), None).len(), 2);
        assert_eq!(*tool_modalities(kinds, Some(&[])), ["image"]);
    }
}
