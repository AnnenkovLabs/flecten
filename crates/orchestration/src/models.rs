//! The model that a schedule or a leading chat names.

use fl_base::{Error, Result};
use fl_config::{HarnessConfig, model_choice_error, parse_address};
use fl_events::{Event, EventKind};
use fl_ports::{ModelSelection, SessionPool};
use fl_proto::model_choice::{ModelChoice, ModelSelected};
use fl_proto::reasoning_effort::ReasoningEffort;

/// The choice behind `provider/model`; one that is not configured is an error.
pub(crate) fn checked_choice(
    config: &HarnessConfig,
    address: &str,
    reasoning: Option<ReasoningEffort>,
) -> Result<ModelChoice> {
    let Some((provider, model)) = parse_address(config, address) else {
        return Err(Error::invalid(format!(
            "model needs the form provider/model: {address}"
        )));
    };
    let (provider, model) = (provider.to_owned(), model.to_owned());
    let choice = ModelChoice {
        provider,
        model,
        reasoning,
        variant: None,
    };
    match model_choice_error(&config.providers, &choice) {
        Some(error) => Err(Error::invalid(error)),
        None => Ok(choice),
    }
}

/// Gives a chat its model and tells the windows.
pub(crate) async fn select_model(
    models: &dyn ModelSelection,
    pool: &dyn SessionPool,
    chat: &str,
    choice: ModelChoice,
) -> Result<()> {
    let selected = models.select(chat, choice).await?;
    let ModelSelected {
        provider,
        model,
        reasoning,
        variant,
        session_id,
    } = selected;
    let choice = ModelChoice {
        provider,
        model,
        reasoning,
        variant,
    };
    pool.publish(Event::new(&session_id, EventKind::ModelSelected(choice)));
    Ok(())
}
