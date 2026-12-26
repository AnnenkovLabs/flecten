//! Lightweight background requests to the small-tasks model: command explanations, chat titles and
//! texts the app asks for.

mod explain;
mod request;
mod titles;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_config::{SmallTasksTarget, small_tasks_target};
use fl_events::event::TitleSource;
use fl_events::storage::SessionSummary;
use fl_events::{Event, EventKind};
use fl_ports::{ChatNames, SessionLogs, TextGenerator};
use fl_proto::reasoning_effort::ReasoningEffort;
use indexmap::{IndexMap, IndexSet};
use tokio::task::JoinSet;

use crate::title_context::is_user_prompt_start;
use crate::{ConfigSource, MakeProvider, command_events, lru};

use request::Limits;

const EXPLAINED_CALLS_LIMIT: usize = 512;
const SESSION_CACHE_LIMIT: usize = 128;

/// The first line of a reply without quotes around it or full stops after it.
pub fn clean_small_task_output(raw: &str, max: usize) -> String {
    let trim = fl_base::strings::trim;
    let mut cleaned = raw
        .split('\n')
        .map(trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    while let Some(inner) = ['"', '\'', '`']
        .into_iter()
        .find_map(|quote| cleaned.strip_prefix(quote)?.strip_suffix(quote))
    {
        cleaned = trim(inner);
    }
    let cleaned = trim(cleaned.trim_end_matches('.'));
    trim(fl_base::utf16::head(cleaned, max)).to_owned()
}

#[derive(Default)]
struct State {
    explained: IndexSet<(String, String)>,
    explanations: IndexMap<[String; 4], String>,
    latest_prompt: IndexMap<String, String>,
    custom_titles: IndexSet<String>,
    prompt_counts: IndexMap<String, usize>,
}

type Publish = Arc<dyn Fn(Event) + Send + Sync>;

struct Inner {
    config: ConfigSource,
    make: MakeProvider,
    logs: Arc<dyn SessionLogs>,
    publish: Publish,
    signal: Abort,
    state: Mutex<State>,
    tasks: Mutex<JoinSet<()>>,
}

/// Runs the small tasks of a workspace. Clones share it.
#[derive(Clone)]
pub struct SmallTasks(Arc<Inner>);

impl SmallTasks {
    pub fn new(
        config: ConfigSource,
        make: MakeProvider,
        logs: Arc<dyn SessionLogs>,
        publish: Arc<dyn Fn(Event) + Send + Sync>,
    ) -> Self {
        Self(Arc::new(Inner {
            config,
            make,
            logs,
            publish,
            signal: Abort::new(),
            state: Mutex::default(),
            tasks: Mutex::default(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tasks(&self) -> MutexGuard<'_, JoinSet<()>> {
        self.0.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps the model from renaming this chat.
    pub fn mark_custom_title(&self, session_id: &str) {
        lru::touch(
            &mut self.state().custom_titles,
            session_id.to_owned(),
            SESSION_CACHE_LIMIT,
        );
    }

    fn has_custom_title(&self, session_id: &str) -> bool {
        self.state().custom_titles.contains(session_id)
    }

    /// Writes down and sends out an event of the app.
    async fn record(&self, event: Event) -> Result<()> {
        let written = self.0.logs.persist(event.clone()).await;
        (self.0.publish)(event);
        written
    }

    /// Watches the events of the chats. Never waits; call inside the runtime.
    pub fn note(&self, event: &Event) {
        if self.0.signal.is_aborted() {
            return;
        }
        let Some(session_id) = event.session() else {
            return;
        };
        if let EventKind::SessionTitled {
            source: TitleSource::User,
            ..
        } = event.kind
        {
            self.mark_custom_title(session_id);
            return;
        }
        if let Some(run) = is_user_prompt_start(event) {
            let prompt = fl_base::utf16::head(fl_base::strings::trim(&run.prompt), 200).to_owned();
            lru::put(
                &mut self.state().latest_prompt,
                session_id.to_owned(),
                prompt,
                SESSION_CACHE_LIMIT,
            );
            if let Some(target) = small_tasks_target(&(self.0.config)()) {
                let (tasks, id, prompt) = (self.clone(), session_id.to_owned(), run.prompt.clone());
                self.track(async move { tasks.title(id, prompt, target).await });
            }
            return;
        }
        let Some((command, wrapping)) = command_events::command_in(event) else {
            return;
        };
        let Some(target) = small_tasks_target(&(self.0.config)()) else {
            return;
        };
        let call = (session_id.to_owned(), command.call_id.clone());
        {
            let mut state = self.state();
            if state.explained.contains(&call) {
                return;
            }
            lru::touch(&mut state.explained, call, EXPLAINED_CALLS_LIMIT);
        }
        let (tasks, id) = (self.clone(), session_id.to_owned());
        self.track(async move { tasks.explain(id, command, wrapping, target).await });
    }

    /// Runs a task in the background; its failure leaves the chat without the extra.
    fn track(&self, work: impl Future<Output = Result<()>> + Send + 'static) {
        let mut tasks = self.tasks();
        while tasks.try_join_next().is_some() {}
        let signal = self.0.signal.clone();
        tasks.spawn(async move {
            // Dropping the work stops its request.
            tokio::select! {
                _ = work => {}
                _ = signal.cancelled() => {}
            }
        });
    }

    /// Stops the background tasks and waits for their end.
    pub fn dispose(&self) -> BoxFuture<'static, ()> {
        self.0.signal.cancel();
        let mut tasks = std::mem::take(&mut *self.tasks());
        Box::pin(async move { while tasks.join_next().await.is_some() {} })
    }
}

impl TextGenerator for SmallTasks {
    fn generate(
        &self,
        system: &str,
        content: &str,
        session_id: Option<&str>,
        signal: Abort,
    ) -> BoxFuture<'static, Result<String>> {
        let tasks = self.clone();
        let (system, content) = (system.to_owned(), content.to_owned());
        let session_id = session_id.map(str::to_owned);
        Box::pin(async move {
            let config = (tasks.0.config)();
            let target = small_tasks_target(&config).unwrap_or_else(|| SmallTasksTarget {
                provider: config.provider.clone(),
                model: config.model.clone(),
                reasoning: ReasoningEffort::None,
                variant: config.variant.clone(),
            });
            let limits = Limits {
                signal,
                timeout: Duration::from_secs(60),
                // A pull request text carries the whole template of the repository.
                tokens: 8000,
                characters: 40_000,
                whole: true,
            };
            tasks
                .complete(session_id, target, system, content, limits)
                .await
        })
    }
}

impl ChatNames for SmallTasks {
    fn rename(&self, session_id: &str, title: &str) -> BoxFuture<'static, Result<SessionSummary>> {
        let (tasks, id, title) = (self.clone(), session_id.to_owned(), title.to_owned());
        Box::pin(async move {
            let session = tasks.0.logs.rename(&id, &title, TitleSource::User).await?;
            tasks.mark_custom_title(&id);
            let event = Event::new(
                &id,
                EventKind::SessionTitled {
                    title: session.title.clone(),
                    source: TitleSource::User,
                },
            );
            // The index already holds the title.
            let _ = tasks.record(event).await;
            Ok(session)
        })
    }
}
