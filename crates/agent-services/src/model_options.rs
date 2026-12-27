//! What of a session follows from its model: transport, capabilities, price and tools.

use std::sync::Arc;

use fl_app_config::{describe_provider_error, unconfigured_provider};
use fl_base::{BoxFuture, Result};
use fl_config::{
    HarnessConfig, context_window, input_modalities, max_output_tokens, model_notes_text, model_of,
};
use fl_events::UsagePrice;
use fl_events::{Event, EventKind};
use fl_ports::{
    ContextLimits, ModelProvider, ModelSelection, PriceSource, SessionOptions, SessionPool,
    SessionUpdate, Tool, ToolRegistry, ToolSource, VisionDescriber, with_spec,
};
use fl_proto::model_choice::{ModelChoice, ModelSelected};
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto::vision::accepts_images;
use fl_session::tools_wait_up_to;

use crate::config::{context_limits, tool_limits, usage_price};
use crate::vision::{Vision, vision_target};
use crate::{MakeProvider, MakeReadTool};

/// The options of a session that its model decides.
#[derive(Clone)]
pub struct SessionModelOptions {
    pub provider: Arc<dyn ModelProvider>,
    pub provider_id: String,
    pub model: String,
    pub max_output_tokens: u64,
    pub reasoning: Option<ReasoningEffort>,
    pub variant: Option<String>,
    pub context: ContextLimits,
    pub price: UsagePrice,
    pub price_for: PriceSource,
    pub audio_types: Option<Vec<String>>,
    pub modalities: Option<Arc<Vec<String>>>,
    pub vision: Option<Arc<dyn VisionDescriber>>,
}

impl SessionModelOptions {
    /// Puts these into the options of a session.
    pub fn apply(self, options: &mut SessionOptions) {
        options.provider = self.provider;
        options.provider_id = self.provider_id;
        options.model = self.model;
        options.max_output_tokens = self.max_output_tokens;
        options.reasoning = self.reasoning;
        options.variant = self.variant;
        options.context = self.context;
        options.price = Some(self.price);
        options.price_for = Some(self.price_for);
        options.audio_types = self.audio_types;
        options.modalities = self.modalities;
        options.vision = self.vision;
    }
}

/// Prices by provider and model; the variant counts only for the model of the chat.
pub(crate) fn price_source(config: &Arc<HarnessConfig>) -> PriceSource {
    let config = config.clone();
    Arc::new(move |provider, model| {
        let definition = fl_config::priced_model(&config, provider, model)?;
        let own = provider == config.provider && model == config.model;
        let variant = config.variant.clone().filter(|_| own);
        Some(Arc::new(move |usage: &fl_events::Usage| {
            fl_config::cost_of(usage, Some(&definition), variant.as_deref())
        }) as UsagePrice)
    })
}

fn usable_vision(
    config: &Arc<HarnessConfig>,
    make: &MakeProvider,
) -> Option<Arc<dyn VisionDescriber>> {
    let (provider, model) = vision_target(config).ok()?;
    if let Some(variant) = config.vision.as_ref().and_then(|v| v.variant.as_ref()) {
        let definition = model_of(config, &provider, &model)?;
        definition.variants.as_ref()?.get(variant)?;
    }
    Some(Arc::new(Vision::new(config.clone(), make.clone())))
}

/// The provider of a configuration, or a stand-in that fails every request with the reason, which
/// is also given back.
pub fn configured_provider(
    config: &HarnessConfig,
    make: &MakeProvider,
) -> (Arc<dyn ModelProvider>, Option<String>) {
    match make(config, None) {
        Ok(provider) => (provider, None),
        Err(error) => {
            let definition = config.providers.get(&config.provider);
            let reason = describe_provider_error(&error, &config.provider, definition);
            (unconfigured_provider(error, &config.model), Some(reason))
        }
    }
}

/// Rebuilds what depends on the model from the config of the chat. Call inside the runtime.
pub fn session_model_options(
    config: &Arc<HarnessConfig>,
    make: &MakeProvider,
    provider: Option<Arc<dyn ModelProvider>>,
) -> SessionModelOptions {
    SessionModelOptions {
        provider: provider.unwrap_or_else(|| configured_provider(config, make).0),
        provider_id: config.provider.clone(),
        model: config.model.clone(),
        max_output_tokens: max_output_tokens(config),
        reasoning: config.reasoning,
        variant: config.variant.clone(),
        context: context_limits(config),
        price: usage_price(config),
        price_for: price_source(config),
        audio_types: fl_config::audio_types(config),
        modalities: input_modalities(config).map(Arc::new),
        vision: usable_vision(config, make),
    }
}

/// The shared catalog and its authorization, with the `read` and `chats` of this model.
pub fn session_model_tools(
    config: &HarnessConfig,
    tools: Arc<dyn ToolRegistry>,
    read_tool: &MakeReadTool,
) -> Arc<dyn ToolRegistry> {
    let no_images = !accepts_images(input_modalities(config).as_deref());
    let reshape = |tool: &Arc<dyn Tool>| {
        let spec = tool.spec();
        if spec.source != ToolSource::Builtin {
            return None;
        }
        match spec.name.as_str() {
            "read" => Some(read_tool(no_images)),
            "chats" => {
                let mut spec = spec.clone();
                let description = fl_base::prompt!("tool-description-chats.md", trim);
                spec.description = format!("{description}\n\n{}", model_notes_text(config));
                Some(with_spec(tool.clone(), spec))
            }
            _ => None,
        }
    };
    let waits = tools_wait_up_to(
        &config.model,
        Some(&config.provider),
        Some(context_window(config)),
    );
    let view = tools.reshape(&reshape).for_model(waits);
    view.set_limits(tool_limits(config));
    view
}

/// A model picked in the window reaches the open chat at once. `options` rebuilds the options of
/// the chat once the choice is saved.
pub fn choose_model(
    models: Arc<dyn ModelSelection>,
    pool: Arc<dyn SessionPool>,
    options: Arc<dyn Fn(&str) -> SessionUpdate + Send + Sync>,
    session_id: String,
    choice: ModelChoice,
) -> BoxFuture<'static, Result<()>> {
    Box::pin(async move {
        let selected: ModelSelected = models.select(&session_id, choice).await?;
        pool.update_session(&session_id, options(&session_id));
        let choice = ModelChoice {
            provider: selected.provider,
            model: selected.model,
            reasoning: selected.reasoning,
            variant: selected.variant,
        };
        pool.publish(Event::new(&session_id, EventKind::ModelSelected(choice)));
        Ok(())
    })
}
