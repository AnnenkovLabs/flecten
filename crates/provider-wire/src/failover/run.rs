//! One request on its way through the targets.

use std::sync::Arc;

use fl_base::{Abort, Error, Result};
use fl_config::FailoverTarget;
use fl_events::provider::{ModelEvent, ModelRequest};
use fl_ports::OnRateLimit;
use futures_util::StreamExt;

use super::kind::{failure_kind, provider_failure};
use super::{Shared, images};
use crate::emit::Emitter;
use crate::error::{FailureKind, ProviderError};
use crate::http::retry_delay;
use crate::output_issue::output_issue;

pub(super) struct Route {
    pub shared: Arc<Shared>,
    pub primary: FailoverTarget,
    pub request: ModelRequest,
    pub has_images: bool,
    pub signal: Abort,
    pub on_rate_limit: Option<OnRateLimit>,
    /// Why the request left the targets before the current one.
    pub reason: Option<&'static str>,
}

/// Another model would refuse the same request too, or hide a wrong key.
fn is_final(kind: FailureKind) -> bool {
    matches!(
        kind,
        FailureKind::Auth | FailureKind::Context | FailureKind::Invalid
    )
}

impl Route {
    pub async fn run(mut self, events: Emitter) -> Result<()> {
        let plan = self.plan();
        let shared = Arc::clone(&self.shared);
        // When every target rests, resting would only hide the real failure.
        let may_rest = plan.iter().any(|target| shared.breaker.can_attempt(target));
        let mut last = None;
        for target in &plan {
            if may_rest && !shared.breaker.can_attempt(target) {
                self.reason.get_or_insert("circuit_open");
                continue;
            }
            match self.ask(target, &events).await? {
                None => return Ok(()),
                failure => last = failure,
            }
        }
        Err(last.unwrap_or_else(|| Error::internal("a failover plan has no targets")))
    }

    /// Models that can see come first when there are images and one of the fallbacks can see.
    fn plan(&self) -> Vec<FailoverTarget> {
        let targets = &self.shared.options.targets;
        let plan = targets.plan(&self.primary);
        if self.has_images {
            let can_see = |target: &&FailoverTarget| targets.supports_images(target);
            let seeing: Vec<_> = plan.iter().skip(1).filter(can_see).cloned().collect();
            if !seeing.is_empty() {
                return plan.into_iter().take(1).chain(seeing).collect();
            }
        }
        plan
    }

    /// Asks one target until it answers. Gives its failure back when the next one may be asked.
    async fn ask(&mut self, target: &FailoverTarget, events: &Emitter) -> Result<Option<Error>> {
        let shared = Arc::clone(&self.shared);
        let mut attempt = 0;
        loop {
            self.signal.check()?;
            let mut has_output = false;
            let Err(error) = self.send(target, events, &mut has_output).await else {
                shared.breaker.record_success(target);
                return Ok(None);
            };
            self.signal.check()?;
            // The model gets the chance to correct itself before another one is asked.
            if output_issue(&error).is_some() {
                return Err(error);
            }
            let kind = failure_kind(&error);
            let failure = provider_failure(error);
            if kind == FailureKind::Aborted {
                return Err(failure);
            }
            self.reason = Some(kind.as_str());
            // A request that is wrong for every target says nothing about this one.
            if !matches!(kind, FailureKind::Context | FailureKind::Invalid) {
                shared.breaker.record_failure(target);
            }
            if has_output || is_final(kind) {
                return Err(failure);
            }
            let waits_long = ProviderError::of(&failure).is_some_and(ProviderError::waits_long);
            let retry = failure.retry();
            let can_retry = retry.allowed && !waits_long && shared.breaker.can_attempt(target);
            if !can_retry || !shared.spend_retry() {
                return Ok(Some(failure));
            }
            let delay = retry_delay(attempt, retry.after);
            attempt += 1;
            if let (FailureKind::RateLimit, Some(tell)) = (kind, &self.on_rate_limit) {
                tell(attempt, delay);
            }
            self.signal.sleep(delay).await?;
        }
    }

    async fn send(
        &self,
        target: &FailoverTarget,
        events: &Emitter,
        has_output: &mut bool,
    ) -> Result<()> {
        let targets = &self.shared.options.targets;
        let is_primary = *target == self.primary;
        let mut request = self.request.clone();
        request.model.clone_from(&target.model);
        if !is_primary && self.has_images && !targets.supports_images(target) {
            images::strip_images(&mut request);
        }
        let provider = targets.resolve(target)?;
        let mut answer = provider.stream(request, self.signal.clone(), self.on_rate_limit.clone());
        // Announced with the first output, so a fallback that fails before it can be replaced.
        let mut is_announced = is_primary;
        while let Some(event) = answer.next().await {
            let event = event?;
            if !is_announced && !matches!(event, ModelEvent::Response { .. }) {
                is_announced = true;
                events.emit(ModelEvent::Route {
                    provider: target.provider.clone(),
                    model: target.model.clone(),
                    reason: self.reason.unwrap_or("unknown").to_owned(),
                });
            }
            *has_output |= !matches!(
                event,
                ModelEvent::Response { .. } | ModelEvent::Usage { .. } | ModelEvent::Route { .. }
            );
            events.emit(event);
        }
        self.shared.set_last_used(target);
        if is_primary {
            self.shared.refill_budget();
        }
        Ok(())
    }
}
