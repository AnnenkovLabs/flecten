//! The limits that the providers of this process reported, so a request that cannot succeed is not
//! sent.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_base::error::LimitKind;
use fl_base::time::now_ms;

use super::RateLimitState;
use crate::number::millis;

/// Whose limits a request counts against.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuotaScope {
    pub provider_id: String,
    pub model: Option<String>,
    /// Models that share one quota.
    pub group: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Part {
    Provider,
    Model(String),
    Group(String),
}

/// After this a quota without a reset time is asked about again.
const QUOTA_RECHECK_MS: i64 = 600_000;

static STATES: LazyLock<Mutex<HashMap<(String, Part), RateLimitState>>> =
    LazyLock::new(Mutex::default);

fn states() -> MutexGuard<'static, HashMap<(String, Part), RateLimitState>> {
    STATES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Remembers what an answer said. A model quota belongs to the group of the model or to the model
/// alone, a request rate to the group, and everything else to the provider.
pub fn record_rate_limit(scope: &QuotaScope, state: &RateLimitState) {
    let part = match (state.kind, &scope.group, &scope.model) {
        (Some(LimitKind::ModelQuota | LimitKind::Rate), Some(group), _) => {
            Part::Group(group.clone())
        }
        (Some(LimitKind::ModelQuota), None, Some(model)) => Part::Model(model.clone()),
        _ => Part::Provider,
    };
    states().insert((scope.provider_id.clone(), part), state.clone());
}

/// The limit that stops a request now: the narrowest one that is still in force.
pub(crate) fn active_rate_limit(scope: &QuotaScope, now: i64) -> Option<RateLimitState> {
    let states = states();
    let group = scope.group.clone().map(Part::Group);
    let model = scope.model.clone().map(Part::Model);
    [group, model, Some(Part::Provider)]
        .into_iter()
        .flatten()
        .filter_map(|part| states.get(&(scope.provider_id.clone(), part)))
        .find(|state| state.limited && is_in_force(state, now))
        .cloned()
}

fn is_in_force(state: &RateLimitState, now: i64) -> bool {
    match state.reset_at {
        Some(at) => at > now,
        None => {
            state.kind == Some(LimitKind::ModelQuota) && now - state.updated_at < QUOTA_RECHECK_MS
        }
    }
}

/// How long the known limits still last; zero when a request may go out or the end is not known.
pub fn rate_limit_delay(scope: &QuotaScope) -> Duration {
    let now = now_ms();
    let reset_at = active_rate_limit(scope, now).and_then(|state| state.reset_at);
    reset_at.map_or(Duration::ZERO, |at| millis(at - now))
}

/// Forgets the limits of a provider, for example after its key changed.
pub fn clear_provider_rate_limits(provider_id: &str) {
    states().retain(|(id, _), _| id != provider_id);
}
