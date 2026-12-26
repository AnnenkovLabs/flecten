//! What happens between the start of a run and its first request.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::{Error, Result};
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRequest};
use fl_events::event::RunRole;
use fl_events::hooks::{HookInput, HookName};
use fl_ports::{PaceMode, ReadTracker, SessionOptions};
use fl_prompt::{PreflightOptions, build_zero_step_preflight};

use crate::available_tools::is_benchmark;
use crate::hooks::SessionHooks;
use crate::run_start::Run;
use crate::runtime::Runtime;

/// Asks the hooks that see a message before the model, and gives what they have to say.
pub(crate) async fn pre_prompt_hooks(run: &Run, hooks: &SessionHooks) -> Result<Vec<String>> {
    let steps = [
        (HookName::SessionStart, "Session"),
        (HookName::UserPromptSubmit, "Prompt"),
    ];
    let mut contexts = Vec::new();
    for (name, blocked) in steps {
        let input = HookInput {
            prompt: Some(run.request.prompt.clone()),
            ..HookInput::default()
        };
        let outcome = hooks.run(name, input, run.active.controller.clone()).await;
        contexts.extend(outcome.context);
        if outcome.blocked {
            let reason = outcome
                .reason
                .unwrap_or_else(|| format!("{} denied the operation", name.as_str()));
            return Err(Error::invalid(format!(
                "{blocked} blocked by hook: {reason}"
            )));
        }
    }
    Ok(contexts)
}

/// What a look at the project gave.
#[derive(Default)]
pub(crate) struct Preflight {
    pub text: Option<String>,
    /// The check of the project that runs beside the work.
    pub check: Option<String>,
}

/// Looks at the project before the first message of a chat.
pub(crate) async fn preflight(
    runtime: &Runtime,
    run: &Run,
    reads: Arc<dyn ReadTracker>,
    pace: PaceMode,
) -> Preflight {
    let options = &run.options;
    let wanted = run.history.is_empty()
        && !run.is_summary_wake()
        && options.role != Some(RunRole::Talker)
        && (options.preflight || is_benchmark());
    if !wanted {
        return Preflight::default();
    }
    let readable = readable(options, &run.active.session_id);
    let bundle = build_zero_step_preflight(
        &options.cwd,
        &run.request.prompt,
        reads,
        PreflightOptions::new(readable),
    );
    let Some(bundle) = bundle.await else {
        return Preflight::default();
    };
    let files: Vec<PathBuf> = bundle.preloaded_files.iter().map(PathBuf::from).collect();
    if !files.is_empty() {
        runtime.diagnostics.warmup(&files);
    }
    // A sprint skips the check of the project, beside the work too.
    let checks = pace != PaceMode::Sprint && (options.shadow_verify || is_benchmark());
    Preflight {
        text: Some(bundle.text),
        check: bundle
            .detected_check_command
            .filter(|command| checks && !command.is_empty()),
    }
}

/// Whether the rules let the model read a file without asking.
fn readable(
    options: &SessionOptions,
    session_id: &str,
) -> Arc<dyn Fn(&Path) -> bool + Send + Sync> {
    let rules = options.permissions.clone();
    let (cwd, session_id) = (
        options.cwd.to_string_lossy().into_owned(),
        session_id.to_owned(),
    );
    Arc::new(move |path| {
        rules.as_ref().is_none_or(|rules| {
            let path = path.to_string_lossy().into_owned();
            let request = PermissionRequest {
                target: Some(path.clone()),
                path: Some(path),
                session_id: Some(session_id.clone()),
                ..PermissionRequest::new(PermissionAction::Read, "read", &cwd)
            };
            rules.check(&request).policy == PermissionPolicy::Allow
        })
    })
}
