//! The mailbox of one side, as sessions and tools use it.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result};
use fl_ports::{ChatRequest, ChildChat, Mailbox};
use fl_proto::subagents::Participant;

use super::letters::Letters;
use super::team::Team;

/// A side by its id. A forgotten subagent has an empty, closed mailbox.
#[derive(Clone)]
pub(super) struct Inbox {
    pub team: Arc<Team>,
    pub owner: String,
}

impl Inbox {
    fn read(&self, question: fn(&Letters) -> bool, gone: bool) -> bool {
        self.team.lock().letters(&self.owner).map_or(gone, question)
    }
}

impl Mailbox for Inbox {
    fn pending(&self) -> bool {
        self.read(Letters::pending, false)
    }

    fn paused(&self) -> bool {
        self.read(|letters| letters.paused, false)
    }

    fn peers_allowed(&self) -> bool {
        self.read(|letters| letters.peers, true)
    }

    fn checkpoint(&self, signal: Abort) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.team.while_paused(&self.owner, &signal).await })
    }

    fn notices(&self) -> String {
        self.team
            .lock()
            .letters_mut(&self.owner)
            .map(Letters::notices)
            .unwrap_or_default()
    }

    fn close_if_empty(&self) -> bool {
        self.team.update(|state| {
            let Some(letters) = state.letters_mut(&self.owner) else {
                return true;
            };
            if letters.pending() || !letters.updates.is_empty() {
                return false;
            }
            letters.closed = true;
            true
        })
    }
}

/// The messages of a subagent, for its own session.
pub(super) struct TeamChat {
    pub participant: Participant,
    pub inbox: Inbox,
}

impl ChildChat for TeamChat {
    fn participant(&self) -> Participant {
        self.participant.clone()
    }

    fn inbox(&self) -> Arc<dyn Mailbox> {
        Arc::new(self.inbox.clone())
    }

    fn execute(&self, request: ChatRequest, signal: Abort) -> BoxFuture<'static, Result<String>> {
        let Inbox { team, owner } = self.inbox.clone();
        Box::pin(async move { team.communicate(&owner, &request, &signal).await })
    }
}
