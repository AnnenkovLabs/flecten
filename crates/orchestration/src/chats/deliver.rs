//! Wakes leading chats with the news of the chats they lead.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result};
use fl_events::command::RunCommand;
use indexmap::IndexMap;

use super::links::{ChatLink, ChatState};
use super::report::{Reported, wake_message};
use super::watch::ChatWatch;
use crate::started::start_run;

impl ChatWatch {
    /// Retries after any finished run; a leader's state change covers its compaction after a run.
    pub(super) async fn wake(&self, chat: &str, finished: bool) -> Result<()> {
        if self.state().waking.contains(chat) {
            return Ok(());
        }
        if !finished
            && !self
                .links
                .list()
                .await?
                .iter()
                .any(|link| link.leader == chat)
        {
            return Ok(());
        }
        self.deliver().await
    }

    /// Wakes the leaders that have news and are free, one delivery after another.
    pub(crate) fn deliver(&self) -> BoxFuture<'static, Result<()>> {
        let Some(watch) = self.this.upgrade() else {
            return Box::pin(std::future::ready(Ok(())));
        };
        let work = Box::pin(async move { watch.deliver_now().await });
        self.delivery.run("wake leaders", work, &Abort::new())
    }

    async fn deliver_now(&self) -> Result<()> {
        // A leader on another computer asks for its news itself.
        let mut due = self.links.list().await?;
        due.retain(|link| {
            !link.delivered && link.state != ChatState::Working && link.away.is_none()
        });
        let mut leaders: IndexMap<String, Vec<ChatLink>> = IndexMap::new();
        for link in due {
            leaders.entry(link.leader.clone()).or_default().push(link);
        }
        for (leader, links) in leaders {
            if !self.closed.is_aborted() && !self.deps.pool.busy(&leader) {
                self.tell(&leader, links).await?;
            }
        }
        Ok(())
    }

    /// The chats with their journals and open questions.
    pub(crate) async fn reported(&self, links: Vec<ChatLink>) -> Result<Vec<Reported>> {
        let mut reported = Vec::new();
        for link in links {
            let events = self.read(&link.chat).await?;
            let questions = self.questions(&link.chat);
            reported.push(Reported {
                link,
                events,
                questions,
            });
        }
        Ok(reported)
    }

    async fn tell(&self, leader: &str, links: Vec<ChatLink>) -> Result<()> {
        let news = self.reported(links).await?;
        let mut working = self.links.list().await?;
        working.retain(|link| link.leader == leader && link.state == ChatState::Working);
        let config = (self.deps.config)();
        let prompt = wake_message(&self.deps.cwd, &config, &news, &working).await;
        self.state().waking.insert(leader.to_owned());
        let run = RunCommand {
            prompt,
            internal: true,
            ..RunCommand::default()
        };
        // Busy or at the task limit: it stays undelivered until the next finished run.
        let woken = start_run(Arc::clone(&self.deps.pool), leader, run)
            .await
            .is_ok();
        let noted = if woken { self.told(news).await } else { Ok(()) };
        self.state().waking.remove(leader);
        noted
    }

    async fn told(&self, news: Vec<Reported>) -> Result<()> {
        for Reported {
            link, questions, ..
        } in news
        {
            let heard = move |current: &mut ChatLink| {
                if current.state == link.state {
                    current.heard(questions.into_iter().map(|question| question.id));
                }
            };
            self.links.update(&link.chat, Box::new(heard)).await?;
        }
        Ok(())
    }
}
