//! A chat keeps its explicit model choice, or the model its saved runs already used.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{BoxFuture, Error, Result};
use fl_config::{HarnessConfig, model_choice_error, parse_address, with_model_choice};
use fl_events::event::RunRole;
use fl_events::{Event, EventKind};
use fl_ports::{ModelSelection, SessionLogs, is_session_id};
use fl_proto::model_choice::{ModelChoice, ModelSelected};
use indexmap::IndexSet;
use tokio::sync::OnceCell;

use crate::lru;

const MAX_TRACKED_SESSIONS: usize = 128;

/// The settings in force now.
pub type ConfigSource = Arc<dyn Fn() -> Arc<HarnessConfig> + Send + Sync>;

#[derive(Default)]
struct State {
    choices: HashMap<String, ModelChoice>,
    loaded: HashMap<String, Arc<OnceCell<()>>>,
    /// Whether the chat has a Talker and a Worker.
    modes: HashMap<String, bool>,
    order: IndexSet<String>,
}

impl State {
    fn touch(&mut self, id: &str) {
        for old in lru::touch(&mut self.order, id.to_owned(), MAX_TRACKED_SESSIONS) {
            self.forget(&old);
        }
    }

    fn forget(&mut self, id: &str) {
        self.order.shift_remove(id);
        self.choices.remove(id);
        self.loaded.remove(id);
        self.modes.remove(id);
    }
}

struct Inner {
    logs: Arc<dyn SessionLogs>,
    current: ConfigSource,
    state: Mutex<State>,
    writes: tokio::sync::Mutex<()>,
}

/// The models of the chats of a workspace. Clones share them.
#[derive(Clone)]
pub struct SessionModels(Arc<Inner>);

fn started_choice(event: &fl_events::event::SessionStarted) -> ModelChoice {
    ModelChoice {
        provider: event.provider.clone(),
        model: event.model.clone(),
        reasoning: event.reasoning,
        variant: event.variant.clone(),
    }
}

impl SessionModels {
    pub fn new(logs: Arc<dyn SessionLogs>, current: ConfigSource) -> Self {
        Self(Arc::new(Inner {
            logs,
            current,
            state: Mutex::default(),
            writes: tokio::sync::Mutex::new(()),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads once what the journal of a chat says about its model. A failed read is tried again.
    pub fn load(&self, id: &str) -> BoxFuture<'static, Result<()>> {
        let (models, id) = (self.clone(), id.to_owned());
        Box::pin(async move {
            if !is_session_id(&id) {
                return Err(Error::invalid(format!("Invalid session id: {id}")));
            }
            let once = {
                let mut state = models.state();
                state.touch(&id);
                state.loaded.entry(id.clone()).or_default().clone()
            };
            once.get_or_try_init(|| models.read(&id)).await.map(|_| ())
        })
    }

    async fn read(&self, id: &str) -> Result<()> {
        let (mut selected, mut started, mut mode) = (None, None, None);
        for envelope in self.0.logs.envelopes(id).await? {
            match envelope.event.kind {
                EventKind::WorkerEvent { .. } => mode = Some(true),
                EventKind::ModelSelected(choice) => selected = Some(choice),
                EventKind::SessionStarted(run) if run.role != Some(RunRole::Worker) => {
                    let talker = run.role == Some(RunRole::Talker);
                    mode = Some(talker);
                    if !talker {
                        started = Some(started_choice(&run));
                    }
                }
                _ => {}
            }
        }
        let mut state = self.state();
        if let Some(mode) = mode {
            state.modes.insert(id.to_owned(), mode);
        }
        if let Some(choice) = selected.or(started) {
            state.choices.entry(id.to_owned()).or_insert(choice);
        }
        Ok(())
    }

    pub fn forget(&self, id: &str) {
        self.state().forget(id);
    }

    /// The settings with the model of the chat in place; without a chat, those for a new one.
    pub fn apply(&self, config: &Arc<HarnessConfig>, id: Option<&str>) -> Arc<HarnessConfig> {
        let choice = {
            let mut state = self.state();
            if let Some(id) = id
                && state.order.contains(id)
            {
                state.touch(id);
            }
            let chosen = id.and_then(|id| state.choices.get(id).cloned());
            chosen.or_else(|| {
                let team = id
                    .and_then(|id| state.modes.get(id).copied())
                    .unwrap_or(config.conversation.enabled);
                team.then(|| config.conversation.worker.clone()).flatten()
            })
        };
        match choice {
            Some(choice) => Arc::new(with_model_choice(config, &choice)),
            None => config.clone(),
        }
    }

    /// Learns the mode and the model of a chat from the start of its runs.
    pub fn note(&self, event: &Event) {
        let (Some(id), EventKind::SessionStarted(run)) = (event.session(), &event.kind) else {
            return;
        };
        if run.role == Some(RunRole::Worker) {
            return;
        }
        let mut state = self.state();
        state.touch(id);
        state
            .modes
            .insert(id.to_owned(), run.role == Some(RunRole::Talker));
        if run.role.is_none() {
            state
                .choices
                .entry(id.to_owned())
                .or_insert_with(|| started_choice(run));
        }
    }

    /// Ends once the choices made so far are written down.
    pub fn settled(&self) -> BoxFuture<'static, ()> {
        let models = self.clone();
        Box::pin(async move {
            drop(models.0.writes.lock().await);
        })
    }
}

impl ModelSelection for SessionModels {
    fn config(&self, session_id: Option<&str>) -> Arc<HarnessConfig> {
        self.apply(&(self.0.current)(), session_id)
    }

    fn choice(&self, session_id: &str) -> Option<ModelChoice> {
        self.state().choices.get(session_id).cloned()
    }

    fn conversation(&self, session_id: Option<&str>) -> bool {
        let known = session_id.and_then(|id| self.state().modes.get(id).copied());
        known.unwrap_or_else(|| (self.0.current)().conversation.enabled)
    }

    fn direct(&self, session_id: &str) {
        let mut state = self.state();
        state.touch(session_id);
        state.modes.insert(session_id.to_owned(), false);
    }

    fn parse(&self, address: &str) -> Result<ModelChoice> {
        let config = (self.0.current)();
        let (provider, model) = parse_address(&config, address).ok_or_else(|| {
            Error::invalid(format!("model needs the form provider/model: {address}"))
        })?;
        let choice = ModelChoice {
            provider: provider.to_owned(),
            model: model.to_owned(),
            reasoning: None,
            variant: None,
        };
        validate_model_choice(&config, &choice)?;
        Ok(choice)
    }

    fn select(
        &self,
        session_id: &str,
        choice: ModelChoice,
    ) -> BoxFuture<'static, Result<ModelSelected>> {
        let (models, id) = (self.clone(), session_id.to_owned());
        Box::pin(async move {
            let _turn = models.0.writes.lock().await;
            models.load(&id).await?;
            let event = Event::new(&id, EventKind::ModelSelected(choice.clone()));
            models.0.logs.persist(event).await?;
            let mut state = models.state();
            state.touch(&id);
            state.choices.insert(id.clone(), choice.clone());
            Ok(ModelSelected::new(id, choice))
        })
    }
}

/// Fails with the reason the choice cannot be used.
pub fn validate_model_choice(config: &HarnessConfig, choice: &ModelChoice) -> Result<()> {
    match model_choice_error(&config.providers, choice) {
        Some(reason) => Err(Error::invalid(reason)),
        None => Ok(()),
    }
}
