//! Commands after which a waiting message goes out by itself.

use std::sync::Arc;

use fl_events::Command;
use fl_events::event::RunRole;
use fl_events::queue::QueueItemMode;

use crate::follow_up::{Next, start_queued};
use crate::runtime::Runtime;

/// The message that a command sends on its way.
pub(crate) struct Wake {
    next: Next,
    /// The user acts again, so the queue no longer waits after their stop.
    clear_hold: bool,
}

/// Commands whose effect decides, not the state before them.
pub(crate) enum LateWake {
    Nothing,
    Item(String),
    /// Messages sent during a compaction go out right after it.
    Compaction,
}

impl Wake {
    /// Decided before the command changes anything.
    pub fn before(runtime: &Runtime, command: &Command) -> Option<Self> {
        let role = runtime.options().role;
        let idle = !runtime.busy();
        match command {
            Command::QueueAdd(add) if role == Some(RunRole::Talker) => {
                let steer = add.mode == Some(QueueItemMode::Steer);
                (steer || idle).then_some(Self {
                    next: if steer {
                        Next::Mode(QueueItemMode::Steer)
                    } else {
                        Next::Any
                    },
                    clear_hold: false,
                })
            }
            // The queue was about to start when the held message stood in its way.
            Command::QueueEdit { id, .. }
            | Command::QueueRemove { id }
            | Command::QueueHold { id, held: false }
                if idle =>
            {
                let mode = runtime.state().queue.refused_by(id)?;
                Some(Self {
                    next: mode.map_or(Next::Any, Next::Mode),
                    clear_hold: false,
                })
            }
            Command::QueueSend { id } if idle => Some(Self {
                next: Next::Item(id.clone()),
                clear_hold: true,
            }),
            Command::QuestionRespond { id, .. } if idle && role != Some(RunRole::Worker) => {
                let question = runtime.questions.get(id)?;
                (question.background == Some(true)).then_some(Self {
                    next: Next::Any,
                    clear_hold: true,
                })
            }
            _ => None,
        }
    }

    pub fn start(self, runtime: &Arc<Runtime>, session_id: &str) {
        if self.clear_hold {
            runtime.state().hold_queue = false;
        }
        start_queued(runtime, session_id, self.next);
    }
}

impl LateWake {
    pub fn of(command: &Command) -> Self {
        match command {
            Command::QueueSend { id } => Self::Item(id.clone()),
            Command::ContextCompact { .. } => Self::Compaction,
            _ => Self::Nothing,
        }
    }

    pub fn wake(self, runtime: &Runtime) -> Option<Wake> {
        if runtime.busy() {
            return None;
        }
        match self {
            Self::Nothing => None,
            Self::Item(id) => Some(Wake {
                next: Next::Item(id),
                clear_hold: true,
            }),
            Self::Compaction => Some(Wake {
                next: Next::Any,
                clear_hold: false,
            }),
        }
    }
}
