//! Targets that failed too often and rest for a while.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use fl_config::FailoverTarget;
use tokio::time::Instant;

#[derive(Default)]
struct Circuit {
    failures: u64,
    open_until: Option<Instant>,
}

pub(super) struct CircuitBreaker {
    failure_threshold: u64,
    cooldown: Duration,
    circuits: Mutex<HashMap<(String, String), Circuit>>,
}

fn key(target: &FailoverTarget) -> (String, String) {
    (target.provider.clone(), target.model.clone())
}

impl CircuitBreaker {
    pub fn new(failure_threshold: Option<u64>, cooldown_ms: Option<u64>) -> Self {
        Self {
            failure_threshold: failure_threshold.unwrap_or(3),
            cooldown: Duration::from_millis(cooldown_ms.unwrap_or(30_000)),
            circuits: Mutex::default(),
        }
    }

    fn circuits(&self) -> MutexGuard<'_, HashMap<(String, String), Circuit>> {
        self.circuits.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// False while the target rests. After that one more failure sends it back to rest.
    pub fn can_attempt(&self, target: &FailoverTarget) -> bool {
        let circuits = self.circuits();
        let open_until = circuits
            .get(&key(target))
            .and_then(|circuit| circuit.open_until);
        open_until.is_none_or(|until| Instant::now() >= until)
    }

    pub fn record_success(&self, target: &FailoverTarget) {
        self.circuits().remove(&key(target));
    }

    pub fn record_failure(&self, target: &FailoverTarget) {
        let mut circuits = self.circuits();
        let circuit = circuits.entry(key(target)).or_default();
        circuit.failures += 1;
        if circuit.failures >= self.failure_threshold {
            circuit.open_until = Some(Instant::now() + self.cooldown);
        }
    }
}
