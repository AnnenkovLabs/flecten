//! The hooks of a session around its calls. Behind a protected provider they see tags in place of
//! secrets, like the model does.

use std::sync::Arc;

use fl_base::Abort;
use fl_events::EventKind;
use fl_events::hooks::{HookInput, HookName, HookOutcome};
use fl_ports::{EventSink, HookRunner, SecretVault};
use serde_json::Value;

#[derive(Clone)]
pub(crate) struct Hooks {
    pub runner: Option<Arc<dyn HookRunner>>,
    pub vault: Option<Arc<dyn SecretVault>>,
    pub emit: EventSink,
}

impl Hooks {
    /// Runs the hooks of an event and shows how they went. Nothing happens without a runner.
    pub async fn run(&self, event: HookName, input: HookInput, signal: &Abort) -> HookOutcome {
        let Some(runner) = &self.runner else {
            return HookOutcome::default();
        };
        let input = match &self.vault {
            Some(vault) => protect_input(&**vault, input),
            None => input,
        };
        let mut outcome = runner.run(event, input, signal.clone()).await;
        if let Some(vault) = &self.vault {
            outcome = protect_outcome(&**vault, outcome);
        }
        for run in &outcome.runs {
            (self.emit)(EventKind::HookFinished {
                hook: Box::new(run.clone()),
            });
        }
        outcome
    }
}

/// Covers the fields the executor fills.
fn protect_input(vault: &dyn SecretVault, mut input: HookInput) -> HookInput {
    let text = |text: &mut Option<String>| {
        if let Some(text) = text {
            *text = vault.protect_text(text);
        }
    };
    let value = |value: &mut Option<Value>| *value = value.take().map(|value| vault.protect(value));
    value(&mut input.tool_args);
    text(&mut input.tool_output);
    text(&mut input.tool_error);
    if let Some(permission) = &mut input.permission {
        text(&mut permission.target);
        text(&mut permission.reason);
    }
    if let Some(subagent) = &mut input.subagent {
        text(&mut subagent.task);
        text(&mut subagent.output);
    }
    for tool in input
        .tool_batch
        .iter_mut()
        .flat_map(|batch| &mut batch.tools)
    {
        value(&mut tool.args);
    }
    input
}

fn protect_outcome(vault: &dyn SecretVault, mut outcome: HookOutcome) -> HookOutcome {
    let runs = outcome.runs.iter_mut();
    let texts = outcome
        .context
        .iter_mut()
        .chain(&mut outcome.reason)
        .chain(&mut outcome.updated_output)
        .chain(runs.flat_map(|run| run.output.iter_mut().chain(&mut run.error)));
    for text in texts {
        *text = vault.protect_text(text);
    }
    if let Some(Value::Object(args)) = outcome
        .updated_input
        .take()
        .map(|args| vault.protect(Value::Object(args)))
    {
        outcome.updated_input = Some(args);
    }
    outcome
}
