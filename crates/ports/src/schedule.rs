//! Commands whose output brings a chat back. Saved schedules have no port: tools reach them through
//! the `schedules.*` commands of the `CommandBus`.

use std::sync::Arc;

use crate::{Job, ProtectText};

/// The output of one watched command on its way to its chat.
pub trait MonitorFeed: Send + Sync {
    /// Takes output as it arrives; each line is an event.
    fn output(&self, chunk: &str);

    /// Ties the feed to the job, whose end is the last event.
    fn attach(&self, job: Arc<dyn Job>);
}

/// Watches commands for chats.
pub trait Monitors: Send + Sync {
    /// Makes a feed for a command that is about to start. `description` names it in each event.
    fn monitor(
        &self,
        chat: &str,
        description: &str,
        timeout_minutes: u32,
        protect: Option<ProtectText>,
    ) -> Arc<dyn MonitorFeed>;
}
