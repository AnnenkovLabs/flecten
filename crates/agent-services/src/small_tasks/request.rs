//! One short request and what it cost.

use std::time::Duration;

use fl_base::{Abort, Error, Result};
use fl_events::event::UsagePurpose;
use fl_events::{Event, EventKind};

use super::{SmallTasks, SmallTasksTarget};
use crate::completion::{Completion, CompletionRequest, complete};

/// What one request may take.
pub(super) struct Limits {
    pub signal: Abort,
    pub timeout: Duration,
    pub tokens: u64,
    pub characters: usize,
    /// A cut reply is an error: half a text must not be published as a whole one.
    pub whole: bool,
}

impl Limits {
    pub(super) fn short() -> Self {
        Self {
            signal: Abort::new(),
            timeout: Duration::from_secs(15),
            tokens: 128,
            characters: 512,
            whole: false,
        }
    }
}

impl SmallTasks {
    pub(super) async fn complete(
        &self,
        session_id: Option<String>,
        target: SmallTasksTarget,
        system: String,
        content: String,
        limits: Limits,
    ) -> Result<String> {
        let signal =
            Abort::any(&[self.0.signal.clone(), limits.signal]).with_timeout(limits.timeout);
        let asked = CompletionRequest {
            provider: target.provider.clone(),
            model: target.model.clone(),
            reasoning: Some(target.reasoning),
            variant: target.variant.clone(),
            system,
            content,
            max_tokens: limits.tokens,
            max_text: limits.characters,
        };
        let config = (self.0.config)();
        let Completion {
            text,
            usage,
            cut,
            duration_ms,
        } = complete(&config, &self.0.make, asked, signal).await?;
        if let (Some(usage), Some(id)) = (usage, session_id) {
            let kind = EventKind::Usage {
                usage,
                purpose: Some(UsagePurpose::SmallTasks),
                provider: Some(target.provider),
                model: Some(target.model),
                duration_ms: Some(duration_ms),
            };
            // A journal that cannot be written loses the receipt, not the text.
            let _ = self.record(Event::new(&id, kind)).await;
        }
        if limits.whole && cut {
            return Err(Error::internal(
                "The model's reply was cut off before its end.",
            ));
        }
        Ok(text)
    }
}
