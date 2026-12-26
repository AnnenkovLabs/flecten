//! Writes skill metadata on request only: the user picks the model and starts the job.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fl_base::{Abort, BoxFuture, Error, Result, task};
use fl_events::usage::Usage;
use fl_ports::{SavedSkillCards, SkillCardStorage};
use fl_proto::model_choice::ModelChoice;
use fl_proto::skills::{
    ReadySkillCard, SkillCard, SkillCardFailure, SkillCardsProgress, SkillCardsSnapshot,
    SkillCardsState, SkillCardsUsage, SkillTrust,
};
use tokio::sync::watch;

use crate::inference::SkillModel;
use crate::load::text_revision;
use crate::schema::{Skill, SkillSource};

/// A model for cards.
pub type CardTarget = SkillModel;

/// What the card job needs from the workspace.
pub trait CardsDeps: Send + Sync {
    /// Whether background selection is on.
    fn enabled(&self) -> bool;
    fn skills(&self) -> Arc<Vec<Skill>>;
    /// The model the user chose; an unknown one is an error.
    fn target(&self, choice: &ModelChoice) -> Result<CardTarget>;
}

/// Cards for the current text of these skills. A damaged file costs accuracy, not the selection.
pub(crate) async fn cards_for(
    skills: &[Skill],
    store: &dyn SkillCardStorage,
) -> HashMap<String, SkillCard> {
    let saved = store.read().await.unwrap_or_default();
    with_cards(skills.to_vec(), saved).await
}

async fn with_cards(skills: Vec<Skill>, saved: SavedSkillCards) -> HashMap<String, SkillCard> {
    let find = move || {
        Ok(skills
            .iter()
            .filter_map(|skill| {
                let card = saved.cards.get(&text_revision(skill)?)?;
                Some((skill.name.clone(), card.clone()))
            })
            .collect::<HashMap<_, _>>())
    };
    task::blocking("skill cards lookup", Box::new(find))
        .await
        .unwrap_or_default()
}

/// The line that tells the agent when to open each skill, for the skills that have one.
pub fn skill_moments<'a>(
    skills: &'a [Skill],
    store: &'a dyn SkillCardStorage,
) -> BoxFuture<'a, HashMap<String, String>> {
    Box::pin(async move {
        cards_for(skills, store)
            .await
            .into_iter()
            .filter_map(|(name, card)| Some((name, card.when?)))
            .collect()
    })
}

struct Job {
    abort: Abort,
    done: watch::Receiver<bool>,
}

pub(crate) struct State {
    job: Option<Job>,
    pub(crate) state: SkillCardsState,
    pub(crate) progress: SkillCardsProgress,
    pub(crate) failed: Vec<SkillCardFailure>,
    pub(crate) usage: SkillCardsUsage,
}

pub(crate) struct Inner {
    pub(crate) deps: Arc<dyn CardsDeps>,
    pub(crate) store: Arc<dyn SkillCardStorage>,
    state: Mutex<State>,
}

impl Inner {
    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The bundled skills ship with descriptions that already say when to use them.
    pub(crate) fn described(&self) -> Vec<Skill> {
        self.deps
            .skills()
            .iter()
            .filter(|s| s.trust == SkillTrust::Trusted && s.source != SkillSource::Builtin)
            .cloned()
            .collect()
    }

    pub(crate) fn charge(&self, usage: Usage, cost: Option<f64>) {
        let total = &mut self.state().usage;
        total.input += usage.input as f64;
        total.output += usage.output as f64;
        total.cached += usage.cached as f64;
        total.cost_usd = total.cost_usd.zip(cost).map(|(total, cost)| total + cost);
    }
}

/// Claims the job, prepares it and lets it run on its own.
async fn start(inner: Arc<Inner>, input: serde_json::Value, all: bool) -> Result<()> {
    let abort = Abort::new();
    let (finished, done) = watch::channel(false);
    {
        let mut state = inner.state();
        if state.job.is_some() {
            return Err(Error::invalid("Skill metadata is already being written."));
        }
        let abort = abort.clone();
        state.job = Some(Job { abort, done });
    }
    let (target, pending, installed) = match inner.prepare(input, all).await {
        Ok(prepared) => prepared,
        Err(error) => {
            inner.state().job = None;
            return Err(error);
        }
    };
    task::spawn(
        "skill cards",
        Box::pin(async move {
            inner.run(target, pending, installed, &abort).await;
            inner.state().job = None;
            let _ = finished.send(true);
        }),
    );
    Ok(())
}

/// The cards of a workspace and the job that writes them.
#[derive(Clone)]
pub struct SkillCards(Arc<Inner>);

impl SkillCards {
    pub fn new(deps: Arc<dyn CardsDeps>, store: Arc<dyn SkillCardStorage>) -> Self {
        Self(Arc::new(Inner {
            deps,
            store,
            state: Mutex::new(State {
                job: None,
                state: SkillCardsState::Idle,
                progress: SkillCardsProgress::default(),
                failed: Vec::new(),
                usage: SkillCardsUsage::default(),
            }),
        }))
    }

    pub fn lookup<'a>(&'a self, skills: &'a [Skill]) -> BoxFuture<'a, HashMap<String, SkillCard>> {
        Box::pin(cards_for(skills, self.0.store.as_ref()))
    }

    pub fn snapshot(&self) -> BoxFuture<'_, Result<SkillCardsSnapshot>> {
        Box::pin(async move {
            // The job is read before the cards: one that ends meanwhile is still "writing", and
            // never "idle" without its last card.
            let (state, progress, failed, usage) = {
                let state = self.0.state();
                (
                    state.state,
                    state.progress,
                    state.failed.clone(),
                    state.usage,
                )
            };
            let skills = self.0.described();
            let saved = self.0.store.read().await?;
            let model = saved.model.clone();
            let cards = with_cards(skills.clone(), saved).await;
            let mut ready = Vec::new();
            let mut missing = Vec::new();
            for skill in skills {
                match cards.get(&skill.name).filter(|card| card.when.is_some()) {
                    Some(card) => ready.push(ReadySkillCard {
                        name: skill.name,
                        card: card.clone(),
                    }),
                    None => missing.push(skill.name),
                }
            }
            Ok(SkillCardsSnapshot {
                enabled: self.0.deps.enabled(),
                state,
                ready,
                missing,
                progress,
                failed,
                model,
                usage,
            })
        })
    }

    /// Starts writing the missing cards, or all of them, and returns the state at the start.
    pub fn write(
        &self,
        input: serde_json::Value,
        all: bool,
    ) -> BoxFuture<'_, Result<SkillCardsSnapshot>> {
        let inner = self.0.clone();
        // Detached, so a caller that goes away cannot leave the job claimed and never started.
        let start = task::detached("skill cards start", Box::pin(start(inner, input, all)));
        Box::pin(async move {
            start.await?;
            self.snapshot().await
        })
    }

    fn stop(&self) -> BoxFuture<'static, ()> {
        let job = self.0.state().job.as_ref().map(|job| {
            job.abort.cancel();
            job.done.clone()
        });
        Box::pin(async move {
            if let Some(mut done) = job {
                let _ = done.wait_for(|done| *done).await;
            }
        })
    }

    pub fn cancel(&self) -> BoxFuture<'_, Result<SkillCardsSnapshot>> {
        Box::pin(async move {
            self.stop().await;
            self.snapshot().await
        })
    }

    /// Stops the job and waits for it.
    pub fn dispose(&self) -> BoxFuture<'static, ()> {
        self.stop()
    }
}
