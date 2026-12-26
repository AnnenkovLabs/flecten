//! Whose words give a run its rights.

use std::sync::{Arc, Mutex, PoisonError};

use fl_events::command::Command;
use fl_events::event::RunRole;
use fl_events::queue::{QueueItem, QueueItemMode};
use fl_ports::{PermissionIntent, SessionOptions};
use fl_proto::actor::{Actor, is_human};

use crate::extras::RunExtras;

/// The words of a person, until something they wrote later takes their place.
type Source = Arc<Mutex<Option<String>>>;

/// The request a person gave last. Runs of delegates keep the authority of the run that started
/// them, and a later message of the person takes it away.
#[derive(Default)]
pub(crate) struct SessionPermissionIntent(Mutex<Source>);

/// What a run may take from the person.
#[derive(Clone, Default)]
pub(crate) struct RunAuthority {
    /// Words of the person, for memory.
    pub user_source: Option<String>,
    pub allow_user_memory: bool,
    /// Reads the words now, for approvals.
    pub read: Option<PermissionIntent>,
}

impl SessionPermissionIntent {
    pub fn for_run(
        &self,
        options: &SessionOptions,
        prompt: &str,
        extras: &RunExtras,
    ) -> RunAuthority {
        let worker = options.role == Some(RunRole::Worker);
        let from_person = !extras.internal && is_human(extras.actor) && !worker;
        let human = from_person && !extras.continuation;
        if human {
            self.revoke();
            *self.current() = Arc::new(Mutex::new(Some(prompt.to_owned())));
        } else if extras.actor == Some(Actor::Agent) {
            // The task of another agent is not covered by what the person asked here before.
            self.revoke();
        }
        let read = options.permission_intent.clone().or_else(|| {
            let source = self.current().clone();
            let read: PermissionIntent = Arc::new(move || {
                source
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
            });
            (!worker).then_some(read)
        });
        let inherited = || {
            let read = options.permission_intent.as_ref().filter(|_| worker);
            read.and_then(|read| read()).filter(|text| !text.is_empty())
        };
        let user_source = if human {
            Some(prompt.to_owned())
        } else if from_person {
            None
        } else {
            inherited()
        };
        RunAuthority {
            allow_user_memory: from_person || user_source.is_some(),
            user_source,
            read,
        }
    }

    /// A message into the running turn, or a change of one, can take the request back.
    pub fn before_command(&self, command: &Command, role: Option<RunRole>, items: &[QueueItem]) {
        if role == Some(RunRole::Worker) {
            return;
        }
        let any = |id: &str, matches: &dyn Fn(&QueueItem) -> bool| {
            items.iter().any(|item| item.id == id && matches(item))
        };
        let revokes = match command {
            Command::QueueAdd(add) => {
                add.mode == Some(QueueItemMode::Steer) && add.actor != Some(Actor::Twin)
            }
            Command::QueueEdit { id, .. } => any(id, &|item| item.mode == QueueItemMode::Steer),
            Command::QueueSend { id } => any(id, &|item| item.actor != Some(Actor::Twin)),
            _ => false,
        };
        if revokes {
            self.revoke();
        }
    }

    fn current(&self) -> std::sync::MutexGuard<'_, Source> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn revoke(&self) {
        *self
            .current()
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}
