//! A model behind a provider.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, Result};
use fl_events::provider::{ModelEvent, ModelRequest};
use futures_util::stream::BoxStream;

use crate::ProviderProtection;

/// The answer of a model as it arrives. It ends with `Done` or an error; dropping it stops the
/// request.
pub type ModelStream = BoxStream<'static, Result<ModelEvent>>;

/// Told before a wait for a rate limit: the number of the attempt and the delay.
pub type OnRateLimit = Arc<dyn Fn(u32, Duration) + Send + Sync>;

/// One provider with one model.
pub trait ModelProvider: Send + Sync {
    /// Id of the provider in the settings.
    fn id(&self) -> &str;

    fn model(&self) -> &str;

    /// Set by the registry for providers whose traffic is protected; the loop applies it.
    fn protection(&self) -> Option<&Arc<dyn ProviderProtection>> {
        None
    }

    /// Provider and model that answered last, where a request may be routed to another one.
    fn last_used(&self) -> Option<(String, String)> {
        None
    }

    /// Sends a request. Retries, rate limits and fallbacks happen inside; what cannot be repeated
    /// is the first error of the stream.
    fn stream(
        &self,
        request: ModelRequest,
        signal: Abort,
        on_rate_limit: Option<OnRateLimit>,
    ) -> ModelStream;
}
