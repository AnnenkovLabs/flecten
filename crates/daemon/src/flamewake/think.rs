//! One `think` of the engine: a request to a model in the chat completions format, streamed back.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, PoisonError};

use fl_app::daemon::model_provider;
use fl_base::error::MissingKey;
use fl_base::redact::redact;
use fl_base::{Abort, Error, Result, task};
use fl_config::{ModelConfig, cost_of};
use fl_events::Usage;
use fl_events::provider::ModelEvent;
use fl_proto_services::flamewake::{FlamewakeDaemonAsk, FlamewakeTell, FlamewakeThoughtCall};
use futures_util::StreamExt;
use serde_json::Value;

use super::models::{Loaded, Models};
use super::request::{Think, request};

/// What one request used and what it cost.
#[derive(Default)]
struct Spent {
    usage: Usage,
    signed_in: bool,
    model: Option<ModelConfig>,
}

impl Models {
    /// Starts the answer to a `think`; a running one of the same id stops.
    pub fn think(self: &Arc<Self>, tell: FlamewakeTell) {
        let FlamewakeTell::Think {
            id,
            provider,
            model,
            messages,
            tools,
            effort,
            max_tokens,
        } = tell
        else {
            return;
        };
        let tell = Think {
            id,
            provider,
            model,
            messages,
            tools,
            effort: effort.as_str().to_owned(),
            max_tokens,
        };
        let abort = Abort::new();
        self.unthink(&tell.id);
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(tell.id.clone(), abort.clone());
        let this = Arc::clone(self);
        task::spawn(
            "flamewake think",
            Box::pin(async move {
                this.run(tell, abort).await;
            }),
        );
    }

    async fn run(&self, tell: Think, abort: Abort) {
        let mut spent = Spent::default();
        let mut loaded = None;
        let outcome = fl_base::abortable(
            Box::pin(self.stream(&tell, &abort, &mut spent, &mut loaded)),
            &abort,
        )
        .await;
        if abort.is_aborted() {
            return;
        }
        let (mut error, mut refused) = (None, false);
        if let Err(failure) = outcome {
            error = Some(redact(&failure.message).into_owned());
            refused = failure.detail::<MissingKey>().is_some()
                || matches!(failure.status(), Some(401 | 403));
        }
        if refused {
            let mut cached = self.cached.lock().await;
            if let (Some(now), Some(used)) = (&*cached, &loaded)
                && Arc::ptr_eq(now, used)
            {
                *cached = None;
            }
        }
        let price = match spent.signed_in {
            true => None,
            false => cost_of(&spent.usage, spent.model.as_ref(), None),
        };
        (self.send)(FlamewakeDaemonAsk::ThoughtEnd {
            id: tell.id.clone(),
            error,
            refused,
            prompt_tokens: spent.usage.input as f64,
            usd: price.unwrap_or(0.0),
        });
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&tell.id);
    }

    async fn stream(
        &self,
        tell: &Think,
        abort: &Abort,
        spent: &mut Spent,
        used: &mut Option<Arc<Loaded>>,
    ) -> Result<()> {
        let loaded = self.config(false).await;
        used.clone_from(&loaded);
        let entry = loaded.as_ref().and_then(|loaded| {
            let definition = loaded.config.providers.get(&tell.provider)?;
            let model = definition.models.get(&tell.model)?;
            (model.disabled != Some(true)).then_some((loaded, definition, model))
        });
        let Some((loaded, definition, model)) = entry else {
            return Err(Error::invalid(format!(
                "The model {}/{} is not set up in Flecten.",
                tell.provider, tell.model
            )));
        };
        spent.signed_in = definition.sign_in.is_some();
        spent.model = Some(model.clone());
        let mut selected = loaded.config.clone();
        selected.provider.clone_from(&tell.provider);
        selected.model.clone_from(&tell.model);
        selected.variant = None;
        selected.failover.enabled = false;
        selected.failover.providers.clear();
        let key = (tell.provider.clone(), tell.model.clone());
        let known = loaded
            .providers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned();
        let selected = Arc::new(selected);
        let adapter = match known {
            Some(adapter) => adapter,
            None => {
                let config = Arc::clone(&selected);
                // A command that prints a key may run.
                let adapter =
                    task::blocking("provider", Box::new(move || model_provider(&config))).await?;
                loaded
                    .providers
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(key, Arc::clone(&adapter));
                adapter
            }
        };
        let mut stream = adapter.stream(request(tell, &selected)?, abort.clone(), None);
        let mut indexes: HashMap<u64, u64> = HashMap::new();
        let mut streamed: HashSet<u64> = HashSet::new();
        let (mut next, mut completed) = (0, 0);
        let thought = |text, call| {
            (self.send)(FlamewakeDaemonAsk::Thought {
                id: tell.id.clone(),
                text,
                call,
            });
        };
        while let Some(event) = stream.next().await {
            match event? {
                ModelEvent::Text { delta } => thought(Some(delta), None),
                ModelEvent::ToolCallProgress { index, name, delta } => {
                    let index = *indexes.entry(index).or_insert_with(|| {
                        next += 1;
                        next - 1
                    });
                    if delta.as_ref().is_some_and(|delta| !delta.is_empty()) {
                        streamed.insert(index);
                    }
                    let args = delta.unwrap_or_default();
                    thought(None, Some(FlamewakeThoughtCall { index, name, args }));
                }
                ModelEvent::ToolCall { name, args, .. } => {
                    let index = completed;
                    completed += 1;
                    next = next.max(completed);
                    if !streamed.contains(&index) {
                        let args = stringify(&args);
                        let name = Some(name);
                        thought(None, Some(FlamewakeThoughtCall { index, name, args }));
                    }
                }
                ModelEvent::Usage { usage, .. } => spent.usage = spent.usage.add(&usage),
                _ => {}
            }
        }
        Ok(())
    }
}

fn stringify(args: &Value) -> String {
    fl_base::json::stringify(args)
}
