//! Tells a chat when the run of a colleague ended without success before it read that chat's
//! message.

use std::sync::{Arc, PoisonError, Weak};

use fl_base::strings::fill;
use fl_base::{Result, prompt, task};
use fl_events::command::{QueueAdd, RunCommand};
use fl_events::queue::QueueItemMode;
use fl_events::{Command, Event, EventKind, RoutedCommand, RunStopReason};
use fl_ports::{SessionPool, Subscription};
use fl_proto::actor::Actor;
use indexmap::IndexSet;

use super::service::{Core, stopped};
use crate::started::{SETTLE, start_run};

/// Looks into the queue of every chat whose run did not end well.
pub(super) fn watch(core: &Arc<Core>) -> Subscription {
    let weak: Weak<Core> = Arc::downgrade(core);
    core.deps.pool.subscribe(Arc::new(move |event: &Event| {
        let EventKind::SessionFinished { result } = &event.kind else {
            return;
        };
        if matches!(result.stop_reason, RunStopReason::Done | RunStopReason::End) {
            return;
        }
        let (Some(chat), Some(core)) = (event.session(), weak.upgrade()) else {
            return;
        };
        let chat = chat.to_owned();
        let work = Box::pin(async move {
            // The session decides only after this event whether a waiting message runs next.
            tokio::time::sleep(SETTLE).await;
            // The notice is a courtesy: a sender that cannot be told keeps working as before.
            let _ = core.tell_unread(&chat).await;
        });
        task::spawn("unread messages", work);
    }))
}

impl Core {
    async fn tell_unread(&self, chat: &str) -> Result<()> {
        if self.deps.pool.busy(chat) {
            return Ok(());
        }
        let activity = self.deps.pool.activity();
        let own = activity.into_iter().find(|entry| entry.session_id == chat);
        let queue = own
            .and_then(|entry| entry.peek.state)
            .map(|state| state.queue);
        // A notice names no sender, so it can never lead to another one.
        let waiting: Vec<(String, String)> = queue
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item.actor == Some(Actor::Agent))
            .filter_map(|item| Some((item.id, item.orchestrator?)))
            .collect();
        if waiting.is_empty() {
            return Ok(());
        }
        // A leader hears of the failed run through its own news.
        let family = self.family(chat).await?;
        let all = self.sessions().await?;
        let title = all.iter().find(|other| other.id == chat);
        let title = title.map_or(chat, |other| &other.title);
        let senders: IndexSet<String> = {
            let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
            waiting
                .into_iter()
                .filter(|(id, from)| !family.contains(from) && told.insert(id.clone()))
                .map(|(_, from)| from)
                .collect()
        };
        let text = fill(
            &prompt!("chats/peer-unread.md", trim),
            &[("chat", chat), ("title", title)],
        )
        .into_owned();
        for from in senders {
            let sender = all.iter().find(|other| other.id == from);
            if sender.is_some_and(|sender| !stopped(sender)) {
                notify(Arc::clone(&self.deps.pool), &from, text.clone()).await?;
            }
        }
        Ok(())
    }
}

/// A working chat reads the notice at its next step, an idle one wakes as it does for news.
async fn notify(pool: Arc<dyn SessionPool>, chat: &str, text: String) -> Result<()> {
    if !pool.busy(chat) {
        let run = RunCommand {
            prompt: text,
            internal: true,
            ..RunCommand::default()
        };
        return start_run(pool, chat, run).await;
    }
    let add = QueueAdd {
        text,
        mode: Some(QueueItemMode::Steer),
        actor: Some(Actor::Agent),
        ..QueueAdd::default()
    };
    let command = RoutedCommand {
        session_id: Some(chat.to_owned()),
        command: Command::QueueAdd(Box::new(add)),
    };
    pool.send(command).await.map(drop)
}
