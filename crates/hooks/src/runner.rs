//! Runs the matching hooks of an event one after another and merges their answers.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Serializer, task, utf16};
use fl_events::hooks::{HookDefinition, HookDefinitions, HookInput, HookName, HookOutcome};
use fl_ports::HookRunner;
use fl_proto::hooks::{HookRun, HookSource, HooksConfig};

use crate::matcher::hook_matches;
use crate::outcome::{can_block, run_one};

const MAX_TOTAL_CONTEXT: usize = 32_000;

/// Reads the hooks in force now.
pub type DefinitionSource = Arc<dyn Fn() -> Arc<HookDefinitions> + Send + Sync>;

/// Told about a hook that ran in the background; the others are in the outcome.
pub type HookReport = Arc<dyn Fn(HookRun) + Send + Sync>;

/// The hooks of the settings, marked as those of the project.
pub fn configured_hooks(config: &HooksConfig) -> HookDefinitions {
    HookName::ALL
        .iter()
        .map(|&event| {
            let hooks = config
                .get(event)
                .iter()
                .map(|configuration| HookDefinition {
                    configuration: configuration.clone(),
                    source: Some(HookSource::Project),
                });
            (event, hooks.collect())
        })
        .collect()
}

struct Runner {
    definitions: DefinitionSource,
    on_run: Option<HookReport>,
    queue: Serializer,
}

/// A runner over the hooks that `definitions` gives. One event at a time runs its hooks.
pub fn create_hook_runner(
    definitions: DefinitionSource,
    on_run: Option<HookReport>,
) -> Arc<dyn HookRunner> {
    Arc::new(Runner {
        definitions,
        on_run,
        queue: Serializer::new(),
    })
}

impl HookRunner for Runner {
    fn has(&self, event: HookName) -> bool {
        (self.definitions)()
            .get(&event)
            .is_some_and(|hooks| hooks.iter().any(|hook| hook.configuration.enabled))
    }

    fn run(
        &self,
        event: HookName,
        input: HookInput,
        signal: Abort,
    ) -> BoxFuture<'static, HookOutcome> {
        let turn = self.queue.turn(&signal);
        let definitions = Arc::clone(&self.definitions);
        let on_run = self.on_run.clone();
        Box::pin(async move {
            // A signal that stops while waiting still dispatches, so every hook reports it.
            let _turn = turn.await.ok();
            dispatch(&definitions(), on_run, event, input, signal).await
        })
    }
}

async fn dispatch(
    definitions: &HookDefinitions,
    on_run: Option<HookReport>,
    event: HookName,
    input: HookInput,
    signal: Abort,
) -> HookOutcome {
    let mut combined = HookOutcome::default();
    let mut context_left = MAX_TOTAL_CONTEXT;
    let background = !can_block(event, &input);
    let matching = definitions
        .get(&event)
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, hook)| {
            hook.configuration.enabled && hook_matches(&hook.configuration, &input)
        });
    for (index, hook) in matching {
        let hook = hook.clone();
        if hook.configuration.is_async && background {
            // shortcut: background hooks are not serialized; add a queue per hook if their file
            // writes start to race.
            let (input, signal, report) = (input.clone(), signal.clone(), on_run.clone());
            task::spawn(
                "hook",
                Box::pin(async move {
                    let completed = run_one(hook, event, index, &input, &signal, true).await;
                    if let Some(report) = report {
                        report(completed.run);
                    }
                }),
            );
            continue;
        }
        let completed = run_one(hook, event, index, &input, &signal, false).await;
        let blocked = completed.blocked();
        combined.runs.push(completed.run);
        if let Some(text) = completed.context {
            let slice = utf16::head(&text, context_left);
            if !slice.is_empty() {
                context_left -= utf16::len(slice);
                combined.context.push(slice.to_owned());
            }
        }
        combined.updated_input = completed.updated_input.or(combined.updated_input);
        combined.updated_output = completed.updated_output.or(combined.updated_output);
        if blocked {
            combined.blocked = true;
            combined.reason = completed.reason;
            break;
        }
    }
    combined
}
