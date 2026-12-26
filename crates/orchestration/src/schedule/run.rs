//! One internal run of a chat, from its start to what its schedules become after it.

use std::sync::Arc;

use fl_base::hash::new_id;
use fl_base::redact::redact;
use fl_base::{Error, Result, task, utf16};
use fl_events::command::RunCommand;
use fl_events::{Command, RoutedCommand, RunResult, RunStopReason};
use fl_proto_services::schedule::{ScheduleEntry, ScheduleOutcome};

use super::ScheduleService;
use super::edit::{finished, not_started, started};
use super::prompt::{News, wake_prompt};
use super::service::Fresh;
use crate::models::{checked_choice, select_model};
use crate::started::watch_start;

const RETRY_MS: i64 = 60_000;
const MAX_TRIES: u32 = 3;
const DETAIL_CHARS: usize = 300;

/// The chat and the entries of a run, busy until it is dropped.
struct Launched {
    service: Arc<ScheduleService>,
    chat: String,
    ids: Vec<String>,
}

impl Drop for Launched {
    fn drop(&mut self) {
        let mut state = self.service.state();
        state.sending.remove(&self.chat);
        for id in &self.ids {
            state.running.remove(id);
        }
    }
}

impl ScheduleService {
    /// The chat of an entry that asks for a new one. A run that did not start leaves it to the next
    /// try, so waiting for a free place never makes a second chat.
    pub(super) fn fresh_chat(&self, entry: &str) -> String {
        let mut state = self.state();
        let made = || Fresh {
            chat: new_id("s"),
            model: None,
        };
        state
            .fresh
            .entry(entry.to_owned())
            .or_insert_with(made)
            .chat
            .clone()
    }

    pub(super) fn launch(&self, chat: String, entries: Vec<ScheduleEntry>, news: Vec<News>) {
        let Some(service) = self.this.upgrade() else {
            return;
        };
        let ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
        let mut state = self.state();
        state.sending.insert(chat.clone());
        state.running.extend(ids.iter().cloned());
        let run = Launched { service, chat, ids };
        state.runs.retain(|run| !run.is_finished());
        let work = Box::pin(async move {
            if let Err(error) = run.go(&entries, news).await {
                run.service.report(&error);
            }
        });
        state.runs.push(task::spawn("scheduled run", work));
    }

    /// Gives a new chat its model before its first run, once.
    async fn choose(&self, chat: &str, entry: &ScheduleEntry) -> Result<()> {
        let Some(model) = entry.model.as_ref().filter(|_| entry.new_chat) else {
            return Ok(());
        };
        let given = |fresh: &Fresh| fresh.model.as_ref() == Some(model);
        if self.state().fresh.get(&entry.id).is_some_and(given) {
            return Ok(());
        }
        let models = &self.options.models;
        let choice = checked_choice(&(self.options.config)(), model, None)?;
        select_model(&**models, &*self.options.pool, chat, choice).await?;
        if let Some(fresh) = self.state().fresh.get_mut(&entry.id) {
            fresh.model = Some(model.clone());
        }
        Ok(())
    }

    async fn started(
        &self,
        chat: String,
        ids: Vec<String>,
        now: i64,
        title: Option<String>,
    ) -> Result<()> {
        {
            let mut state = self.state();
            state.wait.remove(&chat);
            for id in &ids {
                state.forced.remove(id);
                state.wait.remove(id);
                state.fresh.remove(id);
            }
        }
        let own = chat.clone();
        self.change(Box::new(move |entries| {
            let entries = entries
                .into_iter()
                .map(|entry| match ids.contains(&entry.id) {
                    true => started(entry, &own, now),
                    false => Ok(entry),
                });
            entries.collect()
        }))
        .await?;
        if let Some(title) = title {
            self.options.pool.flush(Some(chat.clone())).await?;
            self.options.names.rename(&chat, &title).await?;
        }
        Ok(())
    }
}

impl Launched {
    async fn go(&self, entries: &[ScheduleEntry], news: Vec<News>) -> Result<()> {
        let (service, chat) = (&self.service, &self.chat);
        let now = service.now();
        let title = entries
            .first()
            .filter(|entry| entry.new_chat)
            .map(|entry| entry.title.clone());
        let start = watch_start(&*service.options.pool, chat);
        let noted = {
            let (service, ids) = (Arc::clone(service), self.ids.clone());
            let (chat, begun) = (chat.clone(), start.begun);
            task::detached(
                "scheduled start",
                Box::pin(async move {
                    let begun = begun.await;
                    if begun && let Err(error) = service.started(chat, ids, now, title).await {
                        service.report(&error);
                    }
                    Ok(begun)
                }),
            )
        };
        let ended = async {
            for entry in entries {
                service.choose(chat, entry).await?;
            }
            let run = RunCommand {
                prompt: wake_prompt(entries, &news, now),
                internal: true,
                ..RunCommand::default()
            };
            let command = Command::Run(Box::new(run));
            let command = RoutedCommand {
                session_id: Some(chat.clone()),
                command,
            };
            Ok(service.options.pool.send(command).await?.into_run())
        };
        let ended: Result<Option<RunResult>> = ended.await;
        start.watch.end();
        let begun = noted.await?;
        // Quitting: the saved "running" outcome is settled by the next start.
        if service.is_closed() {
            return Ok(());
        }
        let detail = match &ended {
            Err(error) => &error.message,
            Ok(result) => result.as_ref().map_or("", |result| result.summary.as_str()),
        };
        let detail = utf16::head(&redact(detail), DETAIL_CHARS).to_owned();
        if begun {
            let reason = ended.ok().flatten().map(|result| result.stop_reason);
            return self.ended(reason, detail).await;
        }
        self.failed(news, ended.err(), detail).await
    }

    async fn ended(&self, reason: Option<RunStopReason>, detail: String) -> Result<()> {
        let outcome = match reason {
            Some(RunStopReason::Stopped) => ScheduleOutcome::Stopped,
            Some(RunStopReason::Done | RunStopReason::End) => ScheduleOutcome::Done,
            _ => ScheduleOutcome::Failed,
        };
        // The user stopped what came back by itself: nothing else brings this chat back.
        let stopped = outcome == ScheduleOutcome::Stopped;
        if stopped {
            self.service.silence(&self.chat);
        }
        let (chat, ids) = (self.chat.clone(), self.ids.clone());
        let edit = Box::new(move |entries: Vec<ScheduleEntry>| {
            let entries = entries.into_iter().filter_map(|entry| {
                if stopped && entry.wake && entry.chat == chat {
                    None
                } else if ids.contains(&entry.id) {
                    finished(entry, outcome, &detail)
                } else {
                    Some(entry)
                }
            });
            Ok(entries.collect())
        });
        self.service.change(edit).await
    }

    /// A busy chat or a full task list is only a delay; anything else counts as a failure.
    async fn failed(&self, news: Vec<News>, error: Option<Error>, detail: String) -> Result<()> {
        let (service, chat) = (&self.service, &self.chat);
        service.inbox.restore(chat, news);
        let full = error
            .as_ref()
            .is_some_and(|error| error.code == fl_ports::codes::TASK_LIMIT);
        if full || service.options.pool.running(chat) {
            return Ok(());
        }
        service.report(&error.unwrap_or_else(|| Error::internal("The chat did not start.")));
        let until = service.now() + RETRY_MS;
        let tries = {
            let mut state = service.state();
            for key in self.ids.iter().chain([chat]) {
                state.forced.remove(key);
                let wait = state.wait.entry(key.clone()).or_default();
                wait.until = until;
                wait.tries += 1;
            }
            state.wait.get(chat).map_or(0, |wait| wait.tries)
        };
        if self.ids.is_empty() && tries >= MAX_TRIES {
            service.silence(chat);
        }
        let ids = self.ids.clone();
        let edit = Box::new(move |entries: Vec<ScheduleEntry>| {
            let entries = entries
                .into_iter()
                .map(|entry| match ids.contains(&entry.id) {
                    true => not_started(entry, &detail),
                    false => entry,
                });
            Ok(entries.collect())
        });
        service.change(edit).await
    }
}
