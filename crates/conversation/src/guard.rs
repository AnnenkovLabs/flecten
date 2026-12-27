//! A chat whose live copy is on another computer takes no turns here.

use fl_events::{Event, UsagePrice};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_events::{Command, Message};
use fl_ports::{
    CommandReply, EventListener, SessionHandle, SessionPeek, SessionUpdate, Subscription,
};

/// Fails for a chat that moved to another computer or is on its way. Blocks for one small file.
pub type AssertStays = Arc<dyn Fn(&Path, &str) -> Result<()> + Send + Sync>;

/// The mark is read from the disk at every turn, so it holds across restarts and open handles.
pub(crate) struct Guarded {
    pub chat: Arc<dyn SessionHandle>,
    pub cwd: PathBuf,
    pub session_id: String,
    pub assert_stays: AssertStays,
}

/// Whether a command starts a turn or changes the chat.
fn is_turn(command: &Command) -> bool {
    matches!(
        command,
        Command::Run(_)
            | Command::QueueAdd(_)
            | Command::QueueEdit { .. }
            | Command::QueueHold { .. }
            | Command::QueueRemove { .. }
            | Command::QueueSend { .. }
            | Command::CheckpointRestore { .. }
            | Command::ContextCompact { .. }
    )
}

impl SessionHandle for Guarded {
    fn send(&self, command: Command) -> BoxFuture<'static, Result<CommandReply>> {
        // Read in place: commands sent one after another keep their order.
        if is_turn(&command)
            && let Err(error) = (self.assert_stays)(&self.cwd, &self.session_id)
        {
            return Box::pin(async move { Err(error) });
        }
        self.chat.send(command)
    }

    fn subscribe(&self, listener: EventListener) -> Subscription {
        self.chat.subscribe(listener)
    }

    fn update(&self, change: SessionUpdate) {
        self.chat.update(change);
    }

    fn is_busy(&self) -> bool {
        self.chat.is_busy()
    }

    fn is_running(&self) -> bool {
        self.chat.is_running()
    }

    fn peek(&self) -> SessionPeek {
        self.chat.peek()
    }

    fn waits_for(&self, approval_id: &str) -> bool {
        self.chat.waits_for(approval_id)
    }

    fn session_id(&self) -> Option<String> {
        self.chat.session_id()
    }

    fn history(&self) -> Vec<Message> {
        self.chat.history()
    }

    fn account_usage(&self, receipt: Event, price: UsagePrice) {
        self.chat.account_usage(receipt, price);
    }

    fn append_history(&self, messages: Vec<Message>) {
        self.chat.append_history(messages);
    }

    fn flush(&self) -> BoxFuture<'static, Result<()>> {
        self.chat.flush()
    }

    fn settled(&self) -> BoxFuture<'static, ()> {
        self.chat.settled()
    }

    fn dispose(&self) -> BoxFuture<'static, ()> {
        self.chat.dispose()
    }

    fn release(&self) -> BoxFuture<'static, bool> {
        self.chat.release()
    }
}
