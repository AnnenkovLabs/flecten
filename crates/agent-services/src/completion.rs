//! One request beside the runs of the chats: no tools, no other provider on failure.

use std::time::Instant;

use fl_base::{Abort, Result};
use fl_config::{HarnessConfig, max_output_tokens};
use fl_events::provider::{ModelEvent, ModelRequest, StopReason};
use fl_events::{Message, Usage};
use fl_proto::reasoning_effort::ReasoningEffort;
use futures_util::StreamExt;

use crate::MakeProvider;

/// What is asked and of whom.
pub struct CompletionRequest {
    pub provider: String,
    pub model: String,
    pub reasoning: Option<ReasoningEffort>,
    pub variant: Option<String>,
    pub system: String,
    pub content: String,
    pub max_tokens: u64,
    /// The reply is cut after this many characters.
    pub max_text: usize,
}

pub struct Completion {
    pub text: String,
    pub usage: Option<Usage>,
    pub cut: bool,
    pub duration_ms: f64,
}

pub async fn complete(
    config: &HarnessConfig,
    make: &MakeProvider,
    asked: CompletionRequest,
    signal: Abort,
) -> Result<Completion> {
    let mut selected = config.clone();
    selected.provider = asked.provider;
    selected.model = asked.model.clone();
    selected.reasoning = asked.reasoning;
    selected.variant = asked.variant.clone();
    selected.failover.enabled = false;
    selected.failover.providers.clear();
    let provider = make(&selected, None)?;
    let request = ModelRequest {
        model: asked.model,
        reasoning: asked.reasoning,
        variant: asked.variant,
        system: asked.system,
        messages: vec![Message::user(asked.content)].into(),
        max_tokens: asked.max_tokens.min(max_output_tokens(&selected)),
        ..ModelRequest::default()
    };
    let started = Instant::now();
    let mut stream = provider.stream(request, signal.clone(), None);
    let (mut text, mut usage, mut cut) = (String::new(), None, false);
    while let Some(event) = stream.next().await {
        match event? {
            ModelEvent::Text { delta } => {
                text.push_str(&delta);
                if fl_base::utf16::len(&text) > asked.max_text {
                    cut = true;
                    break;
                }
            }
            ModelEvent::Done { reason, .. } => cut = reason == StopReason::MaxTokens,
            ModelEvent::Usage { usage: told, .. } => usage = Some(told),
            _ => {}
        }
    }
    signal.check()?;
    Ok(Completion {
        text,
        usage,
        cut,
        duration_ms: started.elapsed().as_millis() as f64,
    })
}
