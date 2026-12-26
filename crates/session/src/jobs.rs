//! Background commands of a session: events for the thread, notices for the model.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use fl_base::json::js_number;
use fl_base::markdown::markdown_value;
use fl_base::time::now_ms;
use fl_base::truncate::truncate_middle;
use fl_context::wrap_untrusted;
use fl_events::event::RunRole;
use fl_events::job::{JobView, job_line, tail};
use fl_events::tool::{Provenance, UntrustedSource};
use fl_events::{Event, EventKind};
use fl_ports::{
    JobSnapshot, SteeringMessage, Subscription, TerminalLifecycle, Terminals, TerminalsEvent,
};
use serde_json::Value;

use crate::Emit;

const NOTICE_TAIL_LINES: usize = 12;
/// The last lines can be of any length: a progress bar or a packed file is one line.
const NOTICE_TAIL_BYTES: usize = 8 * 1024;

/// Told when the agent opens or closes a terminal.
pub(crate) type OnTerminalLifecycle = Arc<dyn Fn(TerminalLifecycle) + Send + Sync>;

/// Who hears of terminals, and which session they belong to.
pub(crate) struct JobAudience {
    pub emit: Emit,
    /// The session of the run, or the one the handle has now.
    pub session_id: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub on_lifecycle: Option<OnTerminalLifecycle>,
    pub role: Option<RunRole>,
}

/// Notices of finished commands. Each reaches the session that started the command: at the next
/// step while it runs, or at the start of its next run. Another session never sees it.
pub(crate) struct JobNotices {
    state: Arc<Mutex<State>>,
    subscription: Mutex<Option<Subscription>>,
}

#[derive(Default)]
struct State {
    pending: HashMap<String, Vec<SteeringMessage>>,
    /// Session that started a command, by the id of the command.
    owners: HashMap<String, String>,
}

impl JobNotices {
    pub fn new(terminals: &Arc<dyn Terminals>, audience: JobAudience) -> Self {
        let state = Arc::<Mutex<State>>::default();
        let listener = {
            let (state, terminals) = (state.clone(), Arc::downgrade(terminals));
            Arc::new(move |event: &TerminalsEvent| hear(event, &state, &terminals, &audience))
        };
        Self {
            state,
            subscription: Mutex::new(Some(terminals.on_event(listener))),
        }
    }

    /// Takes the notices for this session.
    pub fn take(&self, session_id: &str) -> Vec<SteeringMessage> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.pending.remove(session_id).unwrap_or_default()
    }

    pub fn dispose(&self) {
        let subscription = self
            .subscription
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(subscription);
    }
}

fn hear(
    event: &TerminalsEvent,
    state: &Mutex<State>,
    terminals: &Weak<dyn Terminals>,
    audience: &JobAudience,
) {
    let lock = || state.lock().unwrap_or_else(PoisonError::into_inner);
    let current = (audience.session_id)();
    match event {
        TerminalsEvent::SessionCreated { .. } | TerminalsEvent::SessionClosed { .. } => {
            if let (Some(owner), Some(tell)) = (current, &audience.on_lifecycle) {
                tell(lifecycle(event, owner, audience.role, terminals));
            }
        }
        TerminalsEvent::JobStarted { job } => {
            let Some(owner) = current else {
                return;
            };
            lock().owners.insert(job.id.clone(), owner.clone());
            (audience.emit)(Event::new(
                &owner,
                EventKind::JobStarted {
                    job: Box::new(job.view(now_ms())),
                },
            ));
        }
        TerminalsEvent::JobCompleted { job, notify, extra } => {
            let Some(owner) = lock().owners.remove(&job.id).or(current) else {
                return;
            };
            let view = job.view(now_ms());
            // The notice waits before anybody hears of the end, so a run that this wakes has it.
            lock()
                .pending
                .entry(owner.clone())
                .or_default()
                .push(SteeringMessage {
                    text: notice_text(&view, job),
                    notice: true,
                    ..SteeringMessage::default()
                });
            (audience.emit)(Event::new(
                &owner,
                EventKind::JobFinished {
                    job: Box::new(view),
                    notify: *notify,
                    checkpoint: extra
                        .as_ref()
                        .and_then(|extra| extra.get("checkpoint").cloned())
                        .filter(|checkpoint| *checkpoint != Value::Null),
                },
            ));
        }
    }
}

fn lifecycle(
    event: &TerminalsEvent,
    session_id: String,
    role: Option<RunRole>,
    terminals: &Weak<dyn Terminals>,
) -> TerminalLifecycle {
    match event {
        TerminalsEvent::SessionCreated { session, title } => {
            let (terminals, id) = (terminals.clone(), session.id().to_owned());
            TerminalLifecycle::Created {
                session_id,
                role,
                id: id.clone(),
                title: title.clone().filter(|title| !title.is_empty()),
                session: session.clone(),
                close: Arc::new(move || {
                    let (terminals, id) = (terminals.upgrade(), id.clone());
                    Box::pin(async move {
                        if let Some(terminals) = terminals {
                            terminals.close(&id).await;
                        }
                        Ok(())
                    })
                }),
            }
        }
        TerminalsEvent::SessionClosed { id } => TerminalLifecycle::Closed {
            session_id,
            role,
            id: id.clone(),
        },
        TerminalsEvent::JobStarted { job } | TerminalsEvent::JobCompleted { job, .. } => {
            TerminalLifecycle::Closed {
                session_id,
                role,
                id: job.id.clone(),
            }
        }
    }
}

fn notice_text(view: &JobView, job: &JobSnapshot) -> String {
    let id = markdown_value(&view.id);
    let mut lines = vec![
        "# Background job notice".to_owned(),
        String::new(),
        format!("- Job identifier: {id}"),
        format!("- Status: {}", markdown_value(view.status.as_str())),
    ];
    if let Some(code) = view.exit_code {
        lines.push(format!("- Exit code: {}", markdown_value(&js_number(code))));
    }
    lines.extend([
        String::new(),
        format!("Background job finished: {}", job_line(view)),
        wrap_untrusted(
            &truncate_middle(&tail(&job.log, NOTICE_TAIL_LINES), NOTICE_TAIL_BYTES).text,
            &Provenance {
                source: UntrustedSource::Shell,
                reference: Some(format!("job {}", view.id)),
            },
        ),
        format!(
            "Full log tool: {}. Operation: {}. Job identifier: {id}.",
            markdown_value("jobs"),
            markdown_value("output"),
        ),
    ]);
    lines.join("\n")
}
