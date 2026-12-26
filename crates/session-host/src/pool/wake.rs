//! Lets the model answer what the user did in a summary, once its session is free.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{prompt, task};
use fl_events::command::RunCommand;
use fl_events::event::ErrorEvent;
use fl_events::{Command, Event};

use super::Inner;

/// A run tells of its end a moment before its session is free, so a busy one is asked again.
const PAUSES: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_millis(50),
    Duration::from_millis(250),
    Duration::from_secs(1),
];

impl Inner {
    /// Starts the runs that summaries ask for, as soon as the event in progress is told.
    pub(super) fn answer_summaries(self: &Arc<Self>) {
        if self.summaries.pending().is_empty() {
            return;
        }
        {
            let mut sessions = self.lock();
            if sessions.disposed {
                return;
            }
            if let Some(wakes) = &mut sessions.wakes {
                *wakes += 1;
                return;
            }
            sessions.wakes = Some(0);
        }
        let pool = Arc::downgrade(self);
        task::spawn(
            "summary wake",
            Box::pin(async move {
                let mut step = 0;
                while let Some(pause) = PAUSES.get(step) {
                    tokio::time::sleep(*pause).await;
                    let Some(pool) = pool.upgrade() else { return };
                    let waits = pool.run_for_summaries();
                    let mut sessions = pool.lock();
                    let asked_again = sessions.wakes.replace(0).is_some_and(|wakes| wakes > 0);
                    step = if asked_again { 0 } else { step + 1 };
                    if !asked_again && (!waits || step == PAUSES.len()) {
                        sessions.wakes = None;
                        return;
                    }
                }
            }),
        );
    }

    /// Whether a session was still busy.
    fn run_for_summaries(self: &Arc<Self>) -> bool {
        let mut busy = false;
        for id in self.summaries.pending() {
            let Some(hosted) = self.known(&id) else {
                continue;
            };
            if self.refuse_editing(Some(&id)).is_err() {
                continue;
            }
            if hosted.handle.is_busy() {
                busy = true;
                continue;
            }
            // The next run that ends asks again.
            let Ok(place) = self.reserve(Some(&id)) else {
                break;
            };
            let Some(context) = self.summaries.take(&id, false) else {
                continue;
            };
            let run = hosted.handle.send(Command::Run(Box::new(RunCommand {
                prompt: prompt!("summary-interaction-notice.md", trim).into_owned(),
                session_id: Some(id.clone()),
                internal: true,
                summary_wake: true,
                contexts: Some(vec![context]),
                ..RunCommand::default()
            })));
            let pool = Arc::clone(self);
            task::spawn(
                "summary run",
                Box::pin(async move {
                    let _place = place;
                    if let Err(error) = run.await {
                        let error = ErrorEvent {
                            code: "summary_interaction_failed".into(),
                            message: error.message,
                            ..ErrorEvent::default()
                        };
                        pool.stream.publish(Event::new(&id, error.into()));
                    }
                }),
            );
        }
        busy
    }
}
