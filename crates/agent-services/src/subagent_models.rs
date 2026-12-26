//! Which model a subagent runs on.

use std::sync::Arc;

use fl_config::{HarnessConfig, with_model_choice};
use fl_events::subagent::SubagentSpec;
use fl_ports::{SubagentChildRunner, SubagentInvocation, SubagentRunnerFactory};
use fl_proto::model_choice::ModelChoice;

/// Saved settings of the type win over its definition; otherwise the invoking session is inherited.
pub fn subagent_model_config(
    config: &Arc<HarnessConfig>,
    spec: &SubagentSpec,
    inherited: Option<&ModelChoice>,
) -> Arc<HarnessConfig> {
    let selected = config
        .subagents
        .models
        .as_ref()
        .and_then(|models| models.get(&spec.id));
    if let Some(selected) = selected {
        return Arc::new(with_model_choice(config, selected));
    }
    let parent = match inherited {
        Some(choice) => Arc::new(with_model_choice(config, choice)),
        None => config.clone(),
    };
    if spec.provider.is_none() && spec.model.is_none() {
        return parent;
    }
    let choice = ModelChoice {
        provider: spec
            .provider
            .clone()
            .unwrap_or_else(|| parent.provider.clone()),
        model: spec.model.clone().unwrap_or_else(|| parent.model.clone()),
        reasoning: None,
        variant: None,
    };
    Arc::new(with_model_choice(&parent, &choice))
}

/// Gives each child the model and budget of the role that calls it, so the model never names them
/// in its tool input.
pub fn subagent_model_factory(
    factory: SubagentRunnerFactory,
    config: &HarnessConfig,
) -> SubagentRunnerFactory {
    let own = ModelChoice {
        provider: config.provider.clone(),
        model: config.model.clone(),
        reasoning: config.reasoning,
        variant: config.variant.clone(),
    };
    Arc::new(move |context| {
        let invocation = factory(context);
        let parent = own.clone();
        let budget = context.task_budget.clone();
        let run = invocation.run_child.clone();
        let run_child: SubagentChildRunner = Arc::new(move |mut request| {
            if budget.is_some() {
                request.task_budget.clone_from(&budget);
            }
            let mut choice = parent.clone();
            if let Some(told) = request.parent_model.take() {
                choice.provider = told.provider;
                choice.model = told.model;
                choice.reasoning = told.reasoning.or(choice.reasoning);
                choice.variant = told.variant.or(choice.variant);
            }
            request.parent_model = Some(choice);
            run(request)
        });
        SubagentInvocation {
            run_child,
            ..invocation
        }
    })
}
