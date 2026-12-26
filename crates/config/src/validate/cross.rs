use fl_proto::Issue;
use fl_proto::model_choice::ModelChoice;

use crate::choice::model_choice_error;
use crate::modalities::can_describe;
use crate::schema::{HarnessConfig, ModelConfig};

fn lacks_variant(model: Option<&ModelConfig>, variant: &Option<String>) -> bool {
    let known = |v: &str| {
        model
            .and_then(|m| m.variants.as_ref())
            .is_some_and(|m| m.contains_key(v))
    };
    variant
        .as_deref()
        .is_some_and(|v| !v.is_empty() && !known(v))
}

/// The provider an optional setting names, or the active one.
fn or_active<'a>(name: &'a str, config: &'a HarnessConfig) -> &'a str {
    if name.is_empty() {
        &config.provider
    } else {
        name
    }
}

pub(super) fn rules(config: &HarnessConfig, issues: &mut Vec<Issue>) {
    let mut add = |path: &str, message: &str| issues.push(Issue::at("", path, message));
    let twin = config.twin.as_ref().and_then(|t| t.model.as_ref());
    let scout = config.skills.scout.as_ref().and_then(|s| s.model.as_ref());
    let roles: [(&str, Option<&ModelChoice>); 4] = [
        ("conversation.talker", config.conversation.talker.as_ref()),
        ("conversation.worker", config.conversation.worker.as_ref()),
        ("twin.model", twin),
        ("skills.scout.model", scout),
    ];
    let roles = roles
        .into_iter()
        .filter_map(|(path, c)| c.map(|c| (path.to_owned(), c)));
    let subagents = config.subagents.models.iter().flatten();
    let subagents = subagents.map(|(id, choice)| (format!("subagents.models.{id}"), choice));
    for (path, choice) in roles.chain(subagents) {
        if let Some(message) = model_choice_error(&config.providers, choice) {
            add(&path, &message);
        }
    }
    if let Some(vision) = config.vision.as_ref().filter(|v| !v.model.is_empty()) {
        let provider = config.providers.get(or_active(&vision.provider, config));
        let model = provider.and_then(|p| p.models.get(&vision.model));
        if !model.is_some_and(|m| m.disabled != Some(true) && can_describe(m)) {
            add("vision.model", "Select a configured model with image input");
        }
        if lacks_variant(model, &vision.variant) {
            let message = "Select a configured variant for the image description model";
            add("vision.variant", message);
        }
    }
    if let Some(small) = config.small_tasks.as_ref().filter(|s| !s.model.is_empty()) {
        let provider = config.providers.get(or_active(&small.provider, config));
        let model = provider.and_then(|p| p.models.get(&small.model));
        let unknown = provider.is_none_or(|p| !p.models.is_empty() && model.is_none());
        if unknown || model.is_some_and(|m| m.disabled == Some(true)) {
            add(
                "smallTasks.model",
                "Select an enabled model for small tasks",
            );
        }
        if lacks_variant(model, &small.variant) {
            add(
                "smallTasks.variant",
                "Select a configured variant for the small tasks model",
            );
        }
    }
    if let Some(translation) = &config.translation
        && translation.enabled
        && !config.conversation.enabled
    {
        let provider = config.providers.get(&translation.provider);
        let model = provider.and_then(|p| p.models.get(&translation.model));
        if model.is_none_or(|m| m.tools == Some(false)) {
            let message = "Select a configured translation model with tool calling support";
            add("translation.model", message);
        }
    }
    if config.failover.enabled && config.failover.providers.is_empty() {
        let message = "enabled failover requires at least one provider/model target";
        add("failover.providers", message);
    }
}
