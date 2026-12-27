//! One run of a subagent and the check of what comes back.

use std::sync::Arc;

use fl_base::BoxFuture;
use fl_base::json::js_number;
use fl_base::strings::trim;
use fl_events::Message;
use fl_events::subagent::{SubagentChildResult, SubagentRunResult, SubagentSpec, SubagentUsage};
use fl_ports::{SubagentChildRequest, SubagentRunOptions, SubagentRunner};

use super::registry::SubagentRegistry;
use super::result::parse_subagent_result;

/// Runs the kinds of a registry.
#[derive(Clone)]
pub struct RegistryRunner {
    registry: Arc<SubagentRegistry>,
}

impl RegistryRunner {
    pub fn new(registry: Arc<SubagentRegistry>) -> Self {
        Self { registry }
    }
}

impl SubagentRunner for RegistryRunner {
    fn run(
        &self,
        agent: &str,
        prompt: &str,
        options: SubagentRunOptions,
    ) -> BoxFuture<'static, SubagentRunResult> {
        let spec = self.registry.get(agent).cloned();
        let Some(spec) = spec else {
            let known: Vec<String> = self
                .registry
                .list()
                .iter()
                .map(|spec| spec.id.clone())
                .collect();
            let mut text = format!(
                "Unknown subagent: {agent}. Registered subagents: {}.",
                names_or_none(&known)
            );
            let asked = trim(agent).to_lowercase();
            let broken = self.registry.broken.iter().find(|file| file.id == asked);
            if let Some(file) = broken {
                text = format!("{text} {}", file.message);
            }
            return Box::pin(async { failure(text, SubagentChildResult::default()) });
        };
        let prompt = prompt.to_owned();
        Box::pin(async move { run(spec, prompt, options).await })
    }
}

async fn run(
    spec: Arc<SubagentSpec>,
    prompt: String,
    options: SubagentRunOptions,
) -> SubagentRunResult {
    let nothing = SubagentChildResult::default;
    if trim(&prompt).is_empty() {
        return failure("Subagent prompt is required.".to_owned(), nothing());
    }
    let signal = options.signal.unwrap_or_default();
    let cancelled = format!("Subagent \"{}\" was cancelled.", spec.id);
    if signal.is_aborted() {
        return failure(cancelled, nothing());
    }
    let child = (options.run_child)(SubagentChildRequest {
        spec: spec.clone(),
        session_id: options.session_id,
        system_prompt: spec.system_prompt.clone(),
        messages: vec![Message::user(prompt)],
        allowed_tools: spec.allowed_tools.clone(),
        permissions: spec.permissions.clone(),
        budget: spec.budget,
        parent_context: options.parent_context,
        signal: signal.clone(),
        task_budget: None,
        parent_model: None,
        flash: false,
        clock: None,
        chat: options.chat,
        on_event: options.on_event,
        parent_permissions: None,
        parent_approvals: None,
        approval_session_id: None,
        ignores_project_rules: false,
        reports_when_cut: false,
        permission_intent: None,
        parent_authorize: None,
        parent_folder: None,
    });
    let mut child = match child.await {
        Ok(child) => child,
        Err(error) => return failure(error.message, nothing()),
    };
    if let Some(error) = child.error.take() {
        return failure(error, child);
    }
    if signal.is_aborted() {
        return failure(cancelled, child);
    }
    // The child is given only the allowed tools, so a call of another one was refused there.
    if let Some(error) = over_budget(&spec, &child) {
        return failure(error, child);
    }
    match parse_subagent_result(&spec, &child.text) {
        Err(error) => failure(error.message, child),
        Ok(data) => SubagentRunResult {
            ok: true,
            summary: child.text,
            data: Some(data),
            error: None,
            usage: child.usage,
        },
    }
}

fn failure(error: String, child: SubagentChildResult) -> SubagentRunResult {
    SubagentRunResult {
        ok: false,
        summary: child.text,
        data: None,
        error: Some(error),
        usage: child.usage,
    }
}

fn over_budget(spec: &SubagentSpec, child: &SubagentChildResult) -> Option<String> {
    let SubagentUsage {
        input,
        output,
        cost,
        ..
    } = child.usage;
    let tokens = input + output;
    let over = |what: &str, spent: String, limit: String| {
        format!(
            "Subagent \"{}\" exceeded its {what} budget: {spent} > {limit}.",
            spec.id
        )
    };
    if let Some(max) = spec.budget.max_tokens.filter(|max| tokens > *max as f64) {
        return Some(over("token", js_number(tokens), max.to_string()));
    }
    let turns = child.turns.unwrap_or(0);
    if let Some(max) = spec.budget.max_turns.filter(|max| turns > *max) {
        return Some(over("turn", turns.to_string(), max.to_string()));
    }
    match (spec.budget.max_cost, cost) {
        (Some(max), Some(cost)) if cost > max => {
            Some(over("cost", js_number(cost), js_number(max)))
        }
        _ => None,
    }
}

pub(super) fn names_or_none(names: &[String]) -> String {
    if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(", ")
    }
}
