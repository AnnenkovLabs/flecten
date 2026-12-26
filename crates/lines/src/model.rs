//! Which model a line uses for its chat, its gate and its scouts.

use fl_config::{HarnessConfig, with_model_choice};
use fl_events::event::RunRole;
use fl_ports::{ModelBinder, ResponseFormat, SessionOptions};
use fl_proto::model_choice::ModelChoice;

/// A model as the settings of a line name it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Wanted {
    Choice(ModelChoice),
    /// `provider/model`, or a model alone.
    Id(String),
}

fn plain(provider: &str, model: &str) -> ModelChoice {
    ModelChoice {
        provider: provider.to_owned(),
        model: model.to_owned(),
        reasoning: None,
        variant: None,
    }
}

/// The settings with the wanted model, else the one chosen for conversations.
pub(crate) fn target(config: &HarnessConfig, wanted: Option<Wanted>) -> HarnessConfig {
    let id = match wanted {
        Some(Wanted::Choice(choice)) => return with_model_choice(config, &choice),
        Some(Wanted::Id(id)) => Some(id).filter(|id| !id.is_empty()),
        None => None,
    };
    let available: Vec<_> = config
        .providers
        .iter()
        .flat_map(|(provider, entry)| {
            entry
                .models
                .iter()
                .filter(|(_, model)| model.disabled != Some(true))
                .map(move |(id, _)| (provider, id))
        })
        .collect();
    let choice = match &id {
        Some(id) => {
            let known = available.iter().find(|(provider, model)| {
                *model == id
                    || id
                        .strip_prefix(provider.as_str())
                        .and_then(|rest| rest.strip_prefix('/'))
                        == Some(model)
            });
            Some(match known {
                Some((provider, model)) => plain(provider, model),
                None => plain(&config.provider, id),
            })
        }
        None => {
            let conversation = &config.conversation;
            conversation
                .talker
                .clone()
                .or_else(|| conversation.worker.clone())
        }
    };
    match choice {
        Some(choice) => with_model_choice(config, &choice),
        None => config.clone(),
    }
}

/// The options of a chat of a line: those of an ordinary chat without what a line does itself, on
/// the model that `config` selects.
pub(crate) fn configure(
    base: &SessionOptions,
    config: &HarnessConfig,
    models: &dyn ModelBinder,
) -> SessionOptions {
    let mut options = SessionOptions {
        system_parts: None,
        prompt_stamp: None,
        memory: None,
        skills: None,
        dictionary: None,
        subagent_runner: None,
        expand_prompt: None,
        take_summary_context: None,
        ..base.clone()
    };
    models.apply(config, &mut options);
    options.role = Some(RunRole::Talker);
    options.response_format = Some(ResponseFormat::Conversation);
    options.language = None;
    options.preflight = false;
    options.critic = false;
    options.shadow_verify = false;
    options.run_loop.parallel_tools = false;
    options
}
