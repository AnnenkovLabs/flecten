//! What a subagent takes from the run that starts it.

use std::sync::Arc;

use fl_ports::{RunClock, SubagentChildRequest, SubagentInvocation, SubagentRunnerFactory};
use fl_proto::difficulty::Difficulty;
use fl_proto::model_choice::ModelChoice;
use fl_proto::reasoning_effort::ReasoningEffort;

/// The run whose subagents inherit.
#[derive(Clone)]
pub struct ParentRun {
    pub provider: String,
    pub model: String,
    pub variant: Option<String>,
    /// The reasoning chosen for this run only.
    pub reasoning: Option<ReasoningEffort>,
    pub difficulty: Option<Difficulty>,
    pub clock: Arc<dyn RunClock>,
}

/// Hands the time, the reasoning and the Flash mode of a run to its subagents.
pub fn inherit_by_children(
    factory: SubagentRunnerFactory,
    parent: ParentRun,
) -> SubagentRunnerFactory {
    Arc::new(move |context| {
        let invocation = factory(context);
        let (run_child, parent) = (invocation.run_child.clone(), parent.clone());
        SubagentInvocation {
            run_child: Arc::new(move |request| run_child(inherit(request, &parent))),
            ..invocation
        }
    })
}

fn inherit(request: SubagentChildRequest, parent: &ParentRun) -> SubagentChildRequest {
    let own = parent.variant.clone().filter(|variant| !variant.is_empty());
    let parent_model = match (parent.reasoning, request.parent_model) {
        (None, given) => given,
        (reasoning, Some(given)) => Some(ModelChoice {
            reasoning,
            variant: given.variant.or(own),
            ..given
        }),
        (reasoning, None) => Some(ModelChoice {
            provider: parent.provider.clone(),
            model: parent.model.clone(),
            reasoning,
            variant: own,
        }),
    };
    SubagentChildRequest {
        clock: Some(parent.clock.child()),
        parent_model,
        flash: request.flash || parent.difficulty == Some(Difficulty::Flash),
        ..request
    }
}
