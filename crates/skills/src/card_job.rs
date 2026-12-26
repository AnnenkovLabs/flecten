//! The job that writes cards: what is pending, how many at once, and when to wait.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use fl_base::error::{Limit, LimitKind};
use fl_base::{Abort, Error, Result, codes, utf16};
use fl_events::usage::Usage;
use fl_proto::Validate;
use fl_proto::model_choice::ModelChoice;
use fl_proto::skills::{SkillCardFailure, SkillCardsProgress, SkillCardsState, SkillCardsUsage};
use futures_util::future::{Either, join_all, select};

use crate::card_writer::write_skill_card;
use crate::cards::{Inner, cards_for};
use crate::inference::SkillModel;
use crate::schema::Skill;

const PARALLEL: usize = 16;
const CARD_TIMEOUT: Duration = Duration::from_secs(180);
const RATE_WAIT: Duration = Duration::from_secs(2);
const MAX_RATE_WAIT: Duration = Duration::from_secs(60);

/// How long to wait out a short request limit, or nothing when waiting would not help.
fn rate_wait(error: &Error) -> Option<Duration> {
    let long = error
        .detail::<Limit>()
        .is_some_and(|limit| limit.kind != LimitKind::Rate);
    if error.status() != Some(429) || error.code == codes::PROVIDER_LIMIT && long {
        return None;
    }
    let wait = error.retry().after.unwrap_or_default().max(RATE_WAIT);
    (wait <= MAX_RATE_WAIT).then_some(wait)
}

impl Inner {
    async fn write_one(
        &self,
        target: &SkillModel,
        skill: &Skill,
        installed: &[Skill],
        signal: &Abort,
        on_start: &(dyn Fn() + Send + Sync),
    ) -> Result<()> {
        let revision = crate::load::skill_text_revision(skill).await;
        let limit = signal.with_timeout(CARD_TIMEOUT);
        let on_usage = |usage: Usage| {
            let cost = target.price.as_ref().and_then(|price| price(&usage));
            self.charge(usage, cost);
        };
        let card = loop {
            let attempt = write_skill_card(target, skill, installed, &on_usage, on_start, &limit);
            match attempt.await {
                Ok(card) => break card,
                // One card's request limit would otherwise fail every card waiting behind it.
                Err(error) => match rate_wait(&error) {
                    Some(wait) => limit.sleep(wait).await?,
                    None => return Err(error),
                },
            }
        };
        let revision =
            revision.ok_or_else(|| Error::invalid("The skill file is no longer readable."))?;
        self.store.save_card(&revision, card).await?;
        self.state().progress.done += 1;
        Ok(())
    }

    pub(crate) async fn prepare(
        &self,
        input: serde_json::Value,
        all: bool,
    ) -> Result<(SkillModel, Vec<Skill>, Vec<Skill>)> {
        let mut choice: ModelChoice = fl_base::json::from_value(input)?;
        choice
            .validate("model")
            .map_err(|issue| Error::invalid(issue.to_string()))?;
        let target = self.deps.target(&choice)?;
        self.store.save_model(choice).await?;
        let installed = self.described();
        let known = if all {
            HashMap::new()
        } else {
            cards_for(&installed, self.store.as_ref()).await
        };
        let pending: Vec<Skill> = installed
            .iter()
            .filter(|s| known.get(&s.name).is_none_or(|card| card.when.is_none()))
            .cloned()
            .collect();
        let mut state = self.state();
        state.state = SkillCardsState::Writing;
        state.progress = SkillCardsProgress {
            total: pending.len() as u64,
            done: 0,
        };
        state.failed.clear();
        state.usage = SkillCardsUsage {
            cost_usd: Some(0.0),
            ..SkillCardsUsage::default()
        };
        Ok((target, pending, installed))
    }

    pub(crate) async fn run(
        &self,
        target: SkillModel,
        pending: Vec<Skill>,
        installed: Vec<Skill>,
        signal: &Abort,
    ) {
        let queue = Mutex::new(VecDeque::from(pending));
        let warm = tokio::sync::Semaphore::new(0);
        let started = || warm.add_permits(1);
        let worker = |first: bool| {
            let (queue, target, installed, started) = (&queue, &target, &installed, &started);
            async move {
                let quiet = || {};
                let on_start: &(dyn Fn() + Send + Sync) = if first { started } else { &quiet };
                loop {
                    let next = queue
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .pop_front();
                    let Some(skill) = next.filter(|_| !signal.is_aborted()) else {
                        break;
                    };
                    let written = self.write_one(target, &skill, installed, signal, on_start);
                    if let Err(error) = written.await
                        && !signal.is_aborted()
                    {
                        self.state().failed.push(SkillCardFailure {
                            name: skill.name,
                            message: utf16::head(&error.message, 500).to_owned(),
                        });
                    }
                    // A card that failed before its first token must not hold the others back.
                    on_start();
                }
            }
        };
        // The others start with the first answer's first token, when the shared prefix can be cached.
        let first = Box::pin(worker(true));
        let warmed = Box::pin(warm.acquire());
        let unfinished = match select(warmed, first).await {
            Either::Left((_, first)) => Some(first),
            Either::Right(_) => None,
        };
        let others = join_all((1..PARALLEL).map(|_| worker(false)));
        match unfinished {
            Some(first) => {
                futures_util::future::join(first, others).await;
            }
            None => {
                others.await;
            }
        }
        let mut state = self.state();
        state.state = match () {
            () if signal.is_aborted() => SkillCardsState::Cancelled,
            () if !state.failed.is_empty() => SkillCardsState::Error,
            () => SkillCardsState::Idle,
        };
    }
}
