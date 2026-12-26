//! The subagents of a chat. They belong to the chat, independently of any single run of it.

use std::sync::Arc;
use std::time::Duration;

use fl_base::hash::new_id;
use fl_base::{Abort, BoxFuture, Result, task};
use fl_events::subagent::SubagentRunResult;
use fl_events::{Event, EventKind};
use fl_ports::{
    ChatRequest, EventSink, Mailbox, SubagentChildRunner, SubagentHost, SubagentInvocation,
    SubagentRunOptions, SubagentStart, SubagentTask,
};
use fl_proto::subagents::{ChatPost, Participant, SubagentInfo, SubagentUpdate, subagent_identity};
use futures_util::future::join_all;
use serde_json::Value;

use super::letters::PARENT;
use super::mailbox::{Inbox, TeamChat};
use super::state::Life;
use super::team::{Team, failed};

/// How many subagents that ended a chat keeps, beside those the parent has not heard of yet.
pub const MAX_COMPLETED_SUBAGENTS: usize = 32;

/// The team of one chat. Clones share it.
#[derive(Clone)]
pub struct SubagentTasks {
    team: Arc<Team>,
}

impl SubagentTasks {
    /// An empty team. `emit` gets the `subagent.*` events of the chat, also between its runs.
    pub fn new(emit: EventSink) -> Self {
        Self {
            team: Arc::new(Team::new(emit)),
        }
    }

    /// The team of a reopened chat, from its journal.
    pub fn for_session(emit: EventSink, history: &[Event], session_id: &str) -> Self {
        let tasks = Self::new(emit);
        tasks.team.lock().restore(history, session_id);
        tasks
    }

    /// Tells the model again which subagents run, after a compaction took them from its history.
    pub fn refresh_roster(&self) {
        let mut state = self.team.lock();
        let open: Vec<String> = state
            .tasks
            .iter()
            .filter(|(_, task)| task.life.result.get().is_none())
            .map(|(id, _)| id.clone())
            .collect();
        for id in open {
            state.announce(&id);
        }
    }

    /// Sends a message of the person; gives its `id`, `to` and `state`.
    pub fn post(&self, post: &ChatPost) -> Result<Value> {
        self.team.update(|state| state.post(post))
    }

    /// Stops every subagent and says how many ran.
    pub fn stop_all(&self) -> usize {
        let ids: Vec<String> = self.team.lock().tasks.keys().cloned().collect();
        ids.iter().filter(|id| self.stop(id)).count()
    }

    /// Stops every subagent, waits for their ends and forgets them.
    pub fn dispose(&self) -> BoxFuture<'static, ()> {
        let tasks = self.clone();
        Box::pin(async move {
            tasks.stop_all();
            let lives: Vec<Arc<Life>> = tasks
                .team
                .lock()
                .tasks
                .values()
                .map(|task| task.life.clone())
                .collect();
            join_all(lives.iter().map(|life| tasks.team.ended(life))).await;
            tasks.team.update(|state| state.tasks.clear());
        })
    }

    fn inbox_of(&self, id: &str) -> Inbox {
        Inbox {
            team: self.team.clone(),
            owner: id.to_owned(),
        }
    }

    fn run_options(
        &self,
        start: &SubagentStart,
        info: &SubagentInfo,
        life: &Life,
        run_child: SubagentChildRunner,
    ) -> SubagentRunOptions {
        let session_id = new_id("s");
        let (team, id, child) = (self.team.clone(), info.id.clone(), session_id.clone());
        SubagentRunOptions {
            run_child,
            signal: Some(life.abort.clone()),
            parent_context: start.context.clone(),
            chat: Some(Arc::new(TeamChat {
                participant: Participant {
                    id: info.id.clone(),
                    name: info.name.clone(),
                },
                inbox: self.inbox_of(&info.id),
            })),
            // Its events keep the id of its own session: that is how an edit of a subagent is
            // found as one of this chat.
            session_id: Some(session_id),
            on_event: Some(Arc::new(move |kind| {
                let event = Box::new(Event::new(&child, kind));
                team.publish(EventKind::SubagentEvent {
                    id: id.clone(),
                    event,
                });
            })),
        }
    }
}

impl SubagentHost for SubagentTasks {
    fn inbox(&self) -> Arc<dyn Mailbox> {
        Arc::new(self.inbox_of(PARENT))
    }

    fn start(
        &self,
        start: SubagentStart,
        invocation: SubagentInvocation,
        session_id: &str,
        call_id: &str,
    ) -> SubagentTask {
        let id = new_id("sa");
        let (task, life) = self.team.update(|state| {
            let (name, avatar) = subagent_identity(state.started);
            let info = SubagentInfo {
                id: id.clone(),
                call_id: call_id.to_owned(),
                name,
                avatar: avatar as u8,
                agent: start.agent.clone(),
                prompt: start.prompt.clone(),
            };
            state.outbox.push_back(EventKind::SubagentStarted {
                subagent: info.clone(),
            });
            let life = state.create(info, session_id);
            if start.allow_peers == Some(false) {
                state.control(&id, SubagentUpdate::Peers { allowed: false });
            }
            (state.tasks[&id].snapshot(), life)
        });
        let options = self.run_options(&start, &task.info, &life, invocation.run_child);
        let run = invocation.runner.run(&start.agent, &start.prompt, options);
        let run = task::detached("subagent", Box::pin(async move { Ok(run.await) }));
        let team = self.team.clone();
        task::spawn(
            "subagent end",
            Box::pin(async move {
                let result = run.await.unwrap_or_else(|error| failed(error.message));
                team.update(|state| state.finish(&id, &life, result));
            }),
        );
        task
    }

    fn wait<'a>(
        &'a self,
        id: &'a str,
        timeout: Duration,
        signal: Abort,
    ) -> BoxFuture<'a, Result<SubagentTask>> {
        Box::pin(async move { self.team.wait_for_task(id, timeout, &signal).await })
    }

    fn finish<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<SubagentRunResult>> {
        Box::pin(async move {
            let (task, life) = self.team.task(id)?;
            let result = self.team.ended(&life).await;
            self.team.lock().parent.updates.shift_remove(&task.info.id);
            Ok(result)
        })
    }

    fn communicate(&self, request: ChatRequest, signal: Abort) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.team.communicate(PARENT, &request, &signal).await })
    }

    fn list(&self) -> Value {
        self.team.lock().list()
    }

    fn get(&self, id: &str) -> Option<SubagentTask> {
        self.team.task(id).ok().map(|(task, _)| task)
    }

    fn pause(&self, id: &str, paused: bool) -> bool {
        self.team
            .update(|state| state.control(id, SubagentUpdate::Pause { paused }))
    }

    fn allow_peers(&self, id: &str, allowed: bool) -> bool {
        self.team
            .update(|state| state.control(id, SubagentUpdate::Peers { allowed }))
    }

    fn stop(&self, id: &str) -> bool {
        self.team.update(|state| state.stop(id))
    }

    fn delete<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let (task, life) = self.team.task(id)?;
            self.stop(&task.info.id);
            let team = self.team.clone();
            let work = async move {
                team.ended(&life).await;
                team.update(|state| {
                    state.publish(&task.info.id, SubagentUpdate::Delete);
                    state.forget(&task.info.id);
                });
                Ok(())
            };
            task::detached("delete subagent", Box::pin(work)).await
        })
    }

    fn running(&self) -> usize {
        let state = self.team.lock();
        let open = |life: &Life| life.result.get().is_none() && !life.abort.is_aborted();
        state.tasks.values().filter(|task| open(&task.life)).count()
    }
}
