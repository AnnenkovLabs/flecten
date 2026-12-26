//! The hooks of a session: those of the settings, then those of its modules.

use std::path::Path;
use std::sync::Arc;

use fl_base::Abort;
use fl_events::hooks::{
    HookDefinitions, HookInput, HookName, HookOutcome, HookRun, NotificationHookPayload,
    NotificationLevel,
};
use fl_events::job::JobStatus;
use fl_events::{Event, EventKind};
use fl_ports::{HookRunner, ModuleSessionPort};

use crate::Emit;
use crate::parts::StartHooks;

/// The hooks of one run, or of one notification.
#[derive(Clone)]
pub(crate) struct SessionHooks {
    session_id: String,
    cwd: String,
    /// What the loop and the tools use.
    pub runner: Option<Arc<dyn HookRunner>>,
    emit: Emit,
}

impl SessionHooks {
    /// The hooks of a module are read at each event, as modules load while a run goes on.
    pub fn new(
        start: &StartHooks,
        configured: &HookDefinitions,
        modules: Option<Arc<dyn ModuleSessionPort>>,
        session_id: &str,
        cwd: &Path,
        emit: Emit,
    ) -> Self {
        let runner = (!configured.is_empty() || modules.is_some()).then(|| {
            let configured = Arc::new(configured.clone());
            let owner = session_id.to_owned();
            let report = reporter(session_id, emit.clone());
            start(
                Arc::new(move || match &modules {
                    None => configured.clone(),
                    Some(modules) => {
                        let mut all = (*configured).clone();
                        for (event, hooks) in modules.hooks(&owner) {
                            all.entry(event).or_default().extend(hooks);
                        }
                        Arc::new(all)
                    }
                }),
                report,
            )
        });
        Self {
            session_id: session_id.to_owned(),
            cwd: cwd.to_string_lossy().into_owned(),
            runner,
            emit,
        }
    }

    /// A runner of configured hooks alone, which reports nothing.
    pub fn configured(
        start: &StartHooks,
        configured: &HookDefinitions,
    ) -> Option<Arc<dyn HookRunner>> {
        let configured = (!configured.is_empty()).then(|| Arc::new(configured.clone()))?;
        Some(start(
            Arc::new(move || configured.clone()),
            Arc::new(|_| {}),
        ))
    }

    /// Without any hooks, for a run that has to be quick.
    pub fn none(session_id: &str, cwd: &Path, emit: Emit) -> Self {
        Self {
            session_id: session_id.to_owned(),
            cwd: cwd.to_string_lossy().into_owned(),
            runner: None,
            emit,
        }
    }

    /// Tells that a hook ran.
    pub fn report(&self) -> Arc<dyn Fn(HookRun) + Send + Sync> {
        reporter(&self.session_id, self.emit.clone())
    }

    /// Runs the hooks of an event and tells which ones ran.
    pub async fn run(&self, event: HookName, input: HookInput, signal: Abort) -> HookOutcome {
        let Some(runner) = &self.runner else {
            return HookOutcome::default();
        };
        let input = HookInput {
            session_id: self.session_id.clone(),
            cwd: self.cwd.clone(),
            ..input
        };
        let outcome = runner.run(event, input, signal).await;
        let report = self.report();
        for hook in &outcome.runs {
            report(hook.clone());
        }
        outcome
    }
}

fn reporter(session_id: &str, emit: Emit) -> Arc<dyn Fn(HookRun) + Send + Sync> {
    let session_id = session_id.to_owned();
    Arc::new(move |hook| {
        emit(Event::new(
            &session_id,
            EventKind::HookFinished {
                hook: Box::new(hook),
            },
        ));
    })
}

/// Runs the notification hooks when a background command ended. It has its own runner, as the
/// session may be idle.
pub(crate) fn notify_job_hook(
    start: &StartHooks,
    configured: &HookDefinitions,
    modules: Option<&Arc<dyn ModuleSessionPort>>,
    cwd: &Path,
    event: &Event,
    emit: &Emit,
) {
    let EventKind::JobFinished {
        job, notify: true, ..
    } = &event.kind
    else {
        return;
    };
    let session_id = &event.session_id;
    let listens = |hooks: &HookDefinitions| {
        hooks
            .get(&HookName::Notification)
            .is_some_and(|hooks| !hooks.is_empty())
    };
    if !listens(configured) && !modules.is_some_and(|modules| listens(&modules.hooks(session_id))) {
        return;
    }
    let hooks = SessionHooks::new(
        start,
        configured,
        modules.cloned(),
        session_id,
        cwd,
        emit.clone(),
    );
    let notification = NotificationHookPayload {
        level: if job.status == JobStatus::Failed {
            NotificationLevel::Error
        } else {
            NotificationLevel::Info
        },
        message: format!("Background job {}: {}", job.id, job.status.as_str()),
        code: Some("job.finished".to_owned()),
    };
    fl_base::task::spawn(
        "job notification",
        Box::pin(async move {
            let input = HookInput {
                notification: Some(notification),
                ..HookInput::default()
            };
            hooks.run(HookName::Notification, input, Abort::new()).await;
        }),
    );
}
