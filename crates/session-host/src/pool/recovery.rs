//! What the user does during a recovery comes before what the recovery would do.

use std::collections::HashSet;
use std::sync::{Arc, Weak};

use fl_ports::RecoveryWatch;

use super::Inner;

/// Ends when it is dropped, or when another recovery begins.
pub(super) struct Watch {
    pool: Weak<Inner>,
    id: u64,
}

impl Watch {
    pub(super) fn new(pool: &Arc<Inner>) -> Self {
        let mut sessions = pool.lock();
        let id = sessions.next();
        sessions.recovery = Some((id, HashSet::new()));
        Self {
            pool: Arc::downgrade(pool),
            id,
        }
    }
}

impl RecoveryWatch for Watch {
    fn untouched(&self, session_id: &str) -> bool {
        let Some(pool) = self.pool.upgrade() else {
            return false;
        };
        let untouched = pool
            .lock()
            .recovery
            .as_ref()
            .is_some_and(|(id, touched)| *id == self.id && !touched.contains(session_id));
        untouched
            && !pool
                .known(session_id)
                .is_some_and(|hosted| hosted.handle.is_busy())
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(pool) = self.pool.upgrade() {
            let mut sessions = pool.lock();
            if sessions
                .recovery
                .as_ref()
                .is_some_and(|(id, _)| *id == self.id)
            {
                sessions.recovery = None;
            }
        }
    }
}
