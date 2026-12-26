//! What the model of a line reads beside the chat itself.

use std::sync::Arc;

use fl_atlas::lines::{attached, device_words, render};
use fl_base::{Abort, Error, prompt};
use fl_events::Message;
use fl_events::message::UserMessage;
use fl_events::provider::ModelRequest;
use fl_ports::{ModelProvider, ModelStream, OnRateLimit, ProviderProtection};
use fl_proto_services::lines::LinesInput;
use futures_util::{TryStreamExt, stream};

use crate::line::Line;
use crate::lock;

/// Puts the memory of the line into the system prompt, and after every message of the person where
/// it came from. Requests beside the conversation pass unchanged.
pub(crate) struct VoiceProvider {
    line: Arc<Line>,
    inner: Arc<dyn ModelProvider>,
}

impl VoiceProvider {
    pub fn new(line: Arc<Line>, inner: Arc<dyn ModelProvider>) -> Arc<Self> {
        Arc::new(Self { line, inner })
    }
}

impl Line {
    fn told(&self, message: &UserMessage) -> Option<String> {
        let sent_at = message.sent_at?;
        let entry = {
            let book = lock(&self.book);
            let mut rows = book.journal.iter().rev();
            rows.find(|row| row.sent_at == Some(sent_at) && row.origin.is_some())
                .cloned()?
        };
        let origin = entry.origin.as_ref()?;
        let voice = match (origin.input, origin.voice_share) {
            (LinesInput::Text, _) => String::new(),
            (LinesInput::Voice, None) => ", by voice".to_owned(),
            (LinesInput::Voice, Some(share)) => format!(", {share}% of it by voice"),
        };
        let device = match &origin.channel {
            Some(channel) => self.home.plugins.title(channel),
            None => device_words(origin.device).to_owned(),
        };
        let from = render(
            &prompt!("lines/sent-from.md"),
            &[("device", &device), ("input", &voice)],
        );
        let mut parts = vec![message.content.clone()];
        // A message of nothing but context already carries it as its text.
        if entry
            .text
            .as_ref()
            .is_some_and(|text| !text.trim().is_empty())
        {
            parts.extend(entry.context.iter().flatten().map(attached));
        }
        let text = parts.join("\n\n");
        let id = &entry.entry.id;
        let actions = entry.actions.as_deref().filter(|text| !text.is_empty());
        let actions = actions.map_or(String::new(), |text| format!("\n\n{text}"));
        Some(format!("{text}\n{from}\nMessage id: {id}{actions}"))
    }
}

impl ModelProvider for VoiceProvider {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn model(&self) -> &str {
        self.inner.model()
    }

    fn protection(&self) -> Option<&Arc<dyn ProviderProtection>> {
        self.inner.protection()
    }

    fn last_used(&self) -> Option<(String, String)> {
        self.inner.last_used()
    }

    fn stream(
        &self,
        mut request: ModelRequest,
        signal: Abort,
        on_rate_limit: Option<OnRateLimit>,
    ) -> ModelStream {
        let conversation = request.prompt_cache_key.as_ref();
        if conversation.is_none_or(|key| key.is_empty()) {
            return self.inner.stream(request, signal, on_rate_limit);
        }
        let (line, inner) = (self.line.clone(), self.inner.clone());
        let prepared = async move {
            request.system = line.memory.prompt(&line.home.options.cwd).await?;
            let messages = request.messages.iter().map(|message| {
                let Message::User(user) = message else {
                    return message.clone();
                };
                match line.told(user) {
                    Some(content) => Message::User(Box::new(UserMessage {
                        content,
                        ..(**user).clone()
                    })),
                    None => message.clone(),
                }
            });
            request.messages = Arc::new(messages.collect());
            Ok::<_, Error>(inner.stream(request, signal, on_rate_limit))
        };
        Box::pin(stream::once(prepared).try_flatten())
    }
}
