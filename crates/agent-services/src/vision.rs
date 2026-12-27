//! Images described by a second model, for a chat whose own model cannot see them.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use fl_base::hash::sha256_hex;
use fl_base::{Abort, BoxFuture, Error, Result, utf16};
use fl_config::{HarnessConfig, cost_of, max_output_tokens, priced_model};
use fl_events::provider::{ModelEvent, ModelRequest, StopReason};
use fl_events::vision::VisionUsage;
use fl_events::{ImagePart, Message, Usage, UsagePrice};
use fl_ports::VisionDescriber;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::vision::can_describe_images;
use futures_util::StreamExt;
use indexmap::IndexMap;

use crate::{MakeProvider, lru};

const CACHE_LIMIT: usize = 64;
const MAX_DESCRIPTION: usize = 60_000;

/// The provider and model that describe images: the chosen one, else the cheapest priced model
/// with image input of the provider.
pub fn vision_target(config: &HarnessConfig) -> Result<(String, String)> {
    let chosen = config.vision.as_ref();
    let provider = chosen
        .map(|vision| vision.provider.as_str())
        .filter(|provider| !provider.is_empty())
        .unwrap_or(&config.provider);
    let definition = config
        .providers
        .get(provider)
        .ok_or_else(|| Error::invalid("Choose an image description provider in Settings."))?;
    let usable = |model: &fl_config::ModelConfig| {
        let modalities = model.modalities.as_ref();
        model.disabled != Some(true)
            && can_describe_images(
                model.vision,
                modalities.and_then(|m| m.input.as_deref()),
                modalities.and_then(|m| m.output.as_deref()),
            )
    };
    if let Some(model) = chosen
        .map(|v| v.model.as_str())
        .filter(|model| !model.is_empty())
    {
        if !definition.models.get(model).is_some_and(usable) {
            return Err(Error::invalid(
                "Choose a model with image input in Settings.",
            ));
        }
        return Ok((provider.to_owned(), model.to_owned()));
    }
    definition
        .models
        .iter()
        .filter(|(_, model)| usable(model))
        .filter_map(|(id, model)| model.cost.as_ref().map(|cost| (cost.input + cost.output, id)))
        .min_by(|left, right| {
            let by_name = || (left.1.to_lowercase(), left.1).cmp(&(right.1.to_lowercase(), right.1));
            left.0.total_cmp(&right.0).then_with(by_name)
        })
        .map(|(_, id)| (provider.to_owned(), id.clone()))
        .ok_or_else(|| {
            Error::invalid(
                "No priced vision model is available for this provider. Select an image description model in Settings.",
            )
        })
}

struct Inner {
    config: Arc<HarnessConfig>,
    make: MakeProvider,
    /// Failed and cancelled requests are never cached.
    cache: Mutex<IndexMap<String, String>>,
}

/// The describer of one configuration; its bounded cache is shared across turns.
pub struct Vision(Arc<Inner>);

impl Vision {
    pub fn new(config: Arc<HarnessConfig>, make: MakeProvider) -> Self {
        Self(Arc::new(Inner {
            config,
            make,
            cache: Mutex::default(),
        }))
    }
}

impl VisionDescriber for Vision {
    fn describe(
        &self,
        image: ImagePart,
        focus: Option<String>,
        signal: Abort,
        on_usage: Arc<dyn Fn(VisionUsage) + Send + Sync>,
    ) -> BoxFuture<'static, Result<String>> {
        let inner = self.0.clone();
        Box::pin(async move { inner.describe(image, focus, signal, on_usage).await })
    }
}

impl Inner {
    async fn describe(
        &self,
        image: ImagePart,
        focus: Option<String>,
        signal: Abort,
        on_usage: Arc<dyn Fn(VisionUsage) + Send + Sync>,
    ) -> Result<String> {
        signal.check()?;
        let config = &self.config;
        let (provider_id, model) = vision_target(config)?;
        let settings = config.vision.as_ref();
        let reasoning = settings
            .and_then(|v| v.reasoning)
            .unwrap_or(ReasoningEffort::None);
        let variant = settings
            .and_then(|v| v.variant.clone())
            .filter(|v| !v.is_empty());
        let definition = priced_model(config, &provider_id, &model);
        if let Some(variant) = &variant
            && !definition
                .as_ref()
                .and_then(|m| m.variants.as_ref())
                .is_some_and(|variants| variants.contains_key(variant))
        {
            return Err(Error::invalid(
                "Choose a variant available for the image description model in Settings.",
            ));
        }
        let part = format!(
            "{:?}",
            (
                &image.media_type,
                &provider_id,
                &model,
                reasoning,
                &variant,
                &focus
            )
        );
        let key = format!(
            "{}{}",
            sha256_hex(image.data.as_bytes()),
            sha256_hex(part.as_bytes())
        );
        let cached = self.cache().get(&key).cloned();
        if let Some(cached) = cached {
            return Ok(cached);
        }
        let mut selected = (**config).clone();
        selected.provider.clone_from(&provider_id);
        selected.model.clone_from(&model);
        selected.variant.clone_from(&variant);
        selected.reasoning = Some(reasoning);
        selected.failover.enabled = false;
        selected.failover.providers.clear();
        let provider = (self.make)(&selected, None)?;
        let price: UsagePrice = {
            let variant = variant.clone();
            Arc::new(move |usage| cost_of(usage, definition.as_ref(), variant.as_deref()))
        };
        let content = focus.filter(|focus| !focus.is_empty()).map_or_else(
            || "Describe this image in detail.".to_owned(),
            |focus| format!("Inspection focus:\n{focus}"),
        );
        let mut message = Message::user(content);
        if let Message::User(user) = &mut message {
            user.images = Some(vec![image]);
        }
        let request = ModelRequest {
            model: model.clone(),
            reasoning: Some(reasoning),
            variant,
            system: fl_base::prompt!("vision.md").into_owned(),
            messages: vec![message].into(),
            max_tokens: max_output_tokens(&selected),
            ..ModelRequest::default()
        };
        let started = Instant::now();
        let told = |usage: Usage, reported: bool| VisionUsage {
            usage,
            reported,
            provider: provider_id.clone(),
            model: model.clone(),
            price: price.clone(),
            duration_ms: started.elapsed().as_millis() as f64,
        };
        let (mut description, mut length) = (String::new(), 0);
        let (mut complete, mut reported, mut requested) = (false, false, true);
        let mut stream = provider.stream(request, signal.clone(), None);
        let outcome = loop {
            let Some(event) = stream.next().await else {
                break Ok(());
            };
            match event {
                Ok(ModelEvent::Text { delta }) => {
                    length += utf16::len(&delta);
                    description.push_str(&delta);
                    if length > MAX_DESCRIPTION {
                        break Err(Error::invalid("Image description exceeded its limit."));
                    }
                }
                Ok(ModelEvent::Usage { usage, .. }) => {
                    reported = true;
                    on_usage(told(usage, true));
                }
                Ok(ModelEvent::Response { response }) => {
                    requested = response.requested != Some(false)
                }
                Ok(ModelEvent::Done { reason, .. }) => complete = reason == StopReason::End,
                Ok(_) => {}
                Err(error) => break Err(error),
            }
        };
        if !reported && requested {
            on_usage(told(Usage::default(), false));
        }
        outcome?;
        signal.check()?;
        if !complete || fl_base::strings::trim(&description).is_empty() {
            return Err(Error::invalid(
                "Image description was incomplete. Retry or choose another vision model in Settings.",
            ));
        }
        lru::put(&mut self.cache(), key, description.clone(), CACHE_LIMIT);
        Ok(description)
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, IndexMap<String, String>> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
