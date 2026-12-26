//! Ends a request whose provider went silent.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use fl_base::Error;
use fl_provider_wire::{Origin, ProviderError, TransportReason};
use tokio::time::{Instant, sleep_until};

const LIMIT: Duration = Duration::from_secs(10 * 60);

/// The moment by which the provider has to say something.
pub(super) struct IdleLimit(Mutex<Instant>);

impl IdleLimit {
    pub fn start() -> Self {
        Self(Mutex::new(Instant::now() + LIMIT))
    }

    /// The provider is alive. During an announced `pause` it may be silent.
    pub fn touch(&self, pause: Duration) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now() + pause + LIMIT;
    }

    /// Ends when the limit has passed, with the error for it.
    pub async fn passed(&self) -> Error {
        loop {
            let end = *self.0.lock().unwrap_or_else(PoisonError::into_inner);
            if Instant::now() >= end {
                let origin = Origin::Transport(TransportReason::Timeout);
                let timeout = ProviderError {
                    retryable: true,
                    ..ProviderError::new(origin)
                };
                return timeout.error("provider request timed out");
            }
            sleep_until(end).await;
        }
    }
}
