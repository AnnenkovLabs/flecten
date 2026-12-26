//! Whether and when a failed request is sent again.

use std::sync::Arc;

use super::failure::{RetryFailure, RetryFailureKind};

/// How much history a retry after a context overflow compacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactStage {
    Half,
    Deep,
}

/// What to do with a failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryDecision {
    pub retry: bool,
    pub delay_ms: u64,
    pub reason: String,
    pub kind: RetryFailureKind,
    pub compact: Option<CompactStage>,
}

/// Limits of a policy.
#[derive(Clone)]
pub struct RetryPolicyOptions {
    pub max_attempts: u32,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    pub jitter: f64,
    pub circuit_breaker_threshold: u32,
    pub circuit_breaker_cooldown_ms: u64,
    pub rate_limit_window_ms: u64,
    /// How often a subscription window without a reset time is tried again.
    pub quota_window_ms: u64,
    /// The longest single wait; a later reset ends the run.
    pub max_limit_wait_ms: u64,
    /// Limit waits in a row before the run stops.
    pub max_limit_waits: u32,
    /// A number from 0 up to 1.
    pub random: Arc<dyn Fn() -> f64 + Send + Sync>,
    /// Epoch milliseconds.
    pub now: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl Default for RetryPolicyOptions {
    fn default() -> Self {
        Self {
            max_attempts: 4,
            base_delay_ms: 500,
            max_delay_ms: 30_000,
            jitter: 0.2,
            circuit_breaker_threshold: 5,
            circuit_breaker_cooldown_ms: 60_000,
            rate_limit_window_ms: 60_000,
            quota_window_ms: 1_800_000,
            max_limit_wait_ms: 6 * 3_600_000,
            max_limit_waits: 12,
            random: Arc::new(|| {
                let bytes = fl_base::hash::random_bytes::<4>();
                f64::from(u32::from_le_bytes(bytes)) / (f64::from(u32::MAX) + 1.0)
            }),
            now: Arc::new(fl_base::time::now_ms),
        }
    }
}

/// The retry state of one session.
#[derive(Clone)]
pub struct RetryPolicy {
    options: RetryPolicyOptions,
    failures: u32,
    attempts: u32,
    open_until: i64,
    limit_waits: u32,
    compactions: u32,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self::new(RetryPolicyOptions::default())
    }
}

fn stop(kind: RetryFailureKind, delay_ms: u64, reason: impl Into<String>) -> RetryDecision {
    RetryDecision {
        retry: false,
        delay_ms,
        reason: reason.into(),
        kind,
        compact: None,
    }
}

fn again(kind: RetryFailureKind, delay_ms: u64, reason: impl Into<String>) -> RetryDecision {
    RetryDecision {
        retry: true,
        ..stop(kind, delay_ms, reason)
    }
}

impl RetryPolicy {
    pub fn new(mut options: RetryPolicyOptions) -> Self {
        options.jitter = options.jitter.clamp(0.0, 1.0);
        Self {
            options,
            failures: 0,
            attempts: 0,
            open_until: 0,
            limit_waits: 0,
            compactions: 0,
        }
    }

    pub fn max_attempts(&self) -> u32 {
        self.options.max_attempts
    }

    fn now(&self) -> i64 {
        (self.options.now)()
    }

    /// Whether the circuit breaker stops requests now.
    pub fn is_open(&mut self) -> bool {
        if self.open_until == 0 {
            return false;
        }
        if self.now() < self.open_until {
            return true;
        }
        self.open_until = 0;
        self.failures = 0;
        false
    }

    /// Counts a failure; true when it opened the circuit breaker.
    pub fn record_failure(&mut self) -> bool {
        self.failures += 1;
        if self.failures < self.options.circuit_breaker_threshold {
            return false;
        }
        let cooldown = i64::try_from(self.options.circuit_breaker_cooldown_ms).unwrap_or(i64::MAX);
        self.open_until = self.now().saturating_add(cooldown);
        true
    }

    pub fn record_success(&mut self) {
        self.failures = 0;
        self.attempts = 0;
        self.open_until = 0;
        self.limit_waits = 0;
        self.compactions = 0;
    }

    /// The backoff before attempt number `attempt`, unless the provider named a delay.
    pub fn delay(&self, attempt: u32, retry_after_ms: Option<u64>) -> u64 {
        if let Some(after) = retry_after_ms {
            return after;
        }
        let max = self.options.max_delay_ms as f64;
        let doubled = 2f64.powi(i32::try_from(attempt).unwrap_or(i32::MAX));
        let ceiling = (self.options.base_delay_ms as f64 * doubled).min(max);
        let spread = ceiling * self.options.jitter * ((self.options.random)() * 2.0 - 1.0);
        (ceiling + spread).min(max).round().max(0.0) as u64
    }

    /// Network and server failures use the attempt budget and the circuit breaker. Limits wait for
    /// the reset the provider reported, with their own counter. A context overflow gets two retries
    /// after compaction.
    pub fn decide(&mut self, failure: &RetryFailure, attempt: Option<u32>) -> RetryDecision {
        use RetryFailureKind as Kind;
        let kind = failure.kind;
        let current = attempt.unwrap_or(self.attempts);
        self.attempts = match attempt {
            None => self.attempts + 1,
            Some(attempt) => self.attempts.max(attempt.saturating_add(1)),
        };
        match kind {
            Kind::Auth | Kind::BadRequest | Kind::Unknown | Kind::Billing => stop(
                kind,
                0,
                format!("{kind} failures are not retryable", kind = kind.as_str()),
            ),
            Kind::Context => self.overflow(),
            Kind::RateLimit | Kind::Quota5h | Kind::QuotaWeekly | Kind::ModelQuota => {
                self.limit(failure)
            }
            _ => self.transient(failure, current),
        }
    }

    fn overflow(&mut self) -> RetryDecision {
        let kind = RetryFailureKind::Context;
        let (stage, reason) = match self.compactions {
            0 => (
                CompactStage::Half,
                "context overflow, compacting older half and retrying",
            ),
            1 => (
                CompactStage::Deep,
                "context still full, compacting remaining history and retrying",
            ),
            _ => return stop(kind, 0, "context failures are not retryable"),
        };
        self.compactions += 1;
        RetryDecision {
            compact: Some(stage),
            ..again(kind, 0, reason)
        }
    }

    fn limit(&mut self, failure: &RetryFailure) -> RetryDecision {
        use RetryFailureKind as Kind;
        let kind = failure.kind;
        let window = failure.window(self.now());
        if matches!(kind, Kind::QuotaWeekly | Kind::ModelQuota) && window.is_none() {
            return stop(kind, 0, "quota exhausted without a reset time");
        }
        let delay = window.unwrap_or(match kind {
            Kind::RateLimit => self.options.rate_limit_window_ms,
            _ => self.options.quota_window_ms,
        });
        if delay > self.options.max_limit_wait_ms {
            return stop(kind, delay, "limit resets later than the wait cap");
        }
        if self.limit_waits >= self.options.max_limit_waits {
            return stop(
                kind,
                0,
                format!("limit persisted after {} waits", self.limit_waits),
            );
        }
        self.limit_waits += 1;
        let reason = match kind {
            Kind::RateLimit => "rate limit reset window",
            _ => "subscription limit reset window",
        };
        again(kind, delay, reason)
    }

    fn transient(&mut self, failure: &RetryFailure, current: u32) -> RetryDecision {
        let kind = failure.kind;
        let now = self.now();
        let remaining = |until: i64| u64::try_from(until.saturating_sub(now)).unwrap_or(0);
        if self.is_open() {
            return stop(kind, remaining(self.open_until), "circuit breaker is open");
        }
        if current >= self.options.max_attempts {
            self.record_failure();
            return stop(
                kind,
                0,
                format!("retry budget exhausted after {current} attempts"),
            );
        }
        if self.record_failure() {
            return stop(kind, remaining(self.open_until), "circuit breaker tripped");
        }
        let window = failure.window(now);
        if let Some(window) = window
            && window > self.options.max_limit_wait_ms
        {
            return stop(
                kind,
                window,
                "the provider asks to wait longer than the wait cap",
            );
        }
        let reason = format!("retryable {} failure", kind.as_str());
        again(kind, self.delay(current, window), reason)
    }
}
