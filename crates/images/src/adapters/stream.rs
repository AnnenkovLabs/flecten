//! The events of an OpenAI style stream.

use fl_base::Result;
use fl_provider_wire::{SseMessage, parse_sse};
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use reqwest::Response;
use serde_json::Value;

use crate::context::ImageContext;
use crate::http::body_of;
use crate::types::ImageService;

pub(super) struct Events<'a> {
    messages: BoxStream<'static, Result<SseMessage>>,
    service: &'a ImageService,
}

impl<'a> Events<'a> {
    pub(super) fn new(
        response: Response,
        context: &ImageContext,
        service: &'a ImageService,
    ) -> Self {
        let messages = parse_sse(body_of(response), Some(context.signal.clone()), None);
        Self { messages, service }
    }

    /// The next event with its `type`.
    pub(super) async fn next(&mut self) -> Result<Option<(String, Value)>> {
        while let Some(message) = self.messages.next().await {
            let data = message?.data;
            if data == "[DONE]" {
                continue;
            }
            let payload: Value =
                fl_base::json::from_str(&data).map_err(|_| self.service.unexpected())?;
            let kind = payload.get("type").and_then(Value::as_str);
            let kind = kind.ok_or_else(|| self.service.unexpected())?.to_owned();
            return Ok(Some((kind, payload)));
        }
        Ok(None)
    }
}
