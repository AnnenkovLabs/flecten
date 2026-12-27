//! The read-only agents of a review: how one is started and how its report is read.

mod brief;
pub(crate) mod plan;
pub(crate) mod reports;
pub(crate) mod suggest;
pub(crate) mod system;
pub(crate) mod user;

use std::sync::Arc;

use fl_base::Abort;
use fl_events::Message;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};
use fl_events::subagent::{SubagentBudget, SubagentSpec, SubagentUsage};
use fl_ports::{EventSink, SubagentChildRequest};
use fl_proto_services::review::ReviewModel;
use serde::de::DeserializeOwned;

use crate::service::ReviewDeps;

pub(crate) use brief::find_brief_paths;

const MAX_PARALLEL: u64 = 8;
/// A slow model that goes in circles spends no budget of tokens for hours.
const MAX_TIME_MS: u64 = 60 * 60 * 1000;
const READ_TOOLS: [&str; 5] = ["read", "media_read", "grep", "glob", "lsp"];

/// Which report an agent owes. It fixes the role, the budget and the schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Report {
    Reviewer,
    Verifier,
    Judge,
    /// Which findings are one defect.
    Same,
    Suggest,
    Brief,
}

impl Report {
    fn role(self) -> &'static str {
        match self {
            Report::Reviewer => "reviewer",
            Report::Verifier => "verifier",
            Report::Judge | Report::Same => "judge",
            Report::Suggest | Report::Brief => "suggest",
        }
    }

    // A child session stops at this many tokens with input counted on every turn, so the numbers
    // leave room for a reviewer that carries a large diff through dozens of turns.
    fn max_tokens(self) -> u64 {
        match self {
            Report::Reviewer => 2_000_000,
            Report::Verifier => 1_000_000,
            Report::Judge | Report::Same => 200_000,
            Report::Suggest | Report::Brief => 500_000,
        }
    }

    fn schema(self) -> std::borrow::Cow<'static, str> {
        match self {
            Report::Reviewer => fl_base::schema!("model/subagent-result.review-reviewer.json"),
            Report::Verifier => fl_base::schema!("model/subagent-result.review-verifier.json"),
            Report::Judge => fl_base::schema!("model/subagent-result.review-judge.json"),
            Report::Same => fl_base::schema!("model/subagent-result.review-same.json"),
            Report::Suggest => fl_base::schema!("model/subagent-result.review-suggest.json"),
            Report::Brief => fl_base::schema!("model/subagent-result.review-brief.json"),
        }
    }
}

pub(crate) struct AgentRequest<'a> {
    pub report: Report,
    /// The job id inside the run: `r1`, `v2`, `j1`.
    pub id: &'a str,
    pub model: &'a ReviewModel,
    pub system: String,
    pub prompt: String,
    pub signal: Abort,
    /// Gets what happens in the session of the agent.
    pub on_event: Option<EventSink>,
}

pub(crate) struct AgentResult<T> {
    pub data: Result<T, String>,
    pub usage: SubagentUsage,
}

/// Models wrap JSON in prose or a fence often enough to look for the object inside.
pub fn parse_report<T: DeserializeOwned>(text: &str) -> Option<T> {
    let trimmed = fl_base::strings::trim(text);
    let value = fl_base::json::parse(trimmed).ok().or_else(|| {
        let start = trimmed.find('{')?;
        let end = trimmed.rfind('}').filter(|end| *end > start)?;
        fl_base::json::parse(&trimmed[start..=end]).ok()
    })?;
    fl_base::json::from_value(value).ok()
}

/// Runs one agent on its own model and returns its validated report. An agent of a run that failed
/// is started once more: a review must not end incomplete over one broken connection.
pub(crate) async fn run_agent<T: DeserializeOwned>(
    deps: &ReviewDeps,
    request: AgentRequest<'_>,
) -> AgentResult<T> {
    let first = run_once(deps, &request).await;
    let is_optional = matches!(request.report, Report::Suggest | Report::Brief);
    if first.data.is_ok() || is_optional || request.signal.is_aborted() {
        return first;
    }
    let mut second = run_once(deps, &request).await;
    second.usage.input += first.usage.input;
    second.usage.output += first.usage.output;
    if let Some(cost) = first.usage.cost {
        second.usage.cost = Some(second.usage.cost.unwrap_or(0.0) + cost);
    }
    second
}

async fn run_once<T: DeserializeOwned>(
    deps: &ReviewDeps,
    request: &AgentRequest<'_>,
) -> AgentResult<T> {
    let failed = |error: String| AgentResult {
        data: Err(error),
        usage: SubagentUsage::default(),
    };
    let schema = match fl_base::json::parse(&request.report.schema()) {
        Ok(schema) => schema,
        Err(error) => return failed(error.message),
    };
    let role = request.report.role();
    let allowed_tools: Vec<String> = READ_TOOLS.map(str::to_owned).to_vec();
    let permissions = vec![
        PermissionRule::new(PermissionAction::Read, PermissionPolicy::Allow),
        PermissionRule::new(PermissionAction::Shell, PermissionPolicy::Deny),
        PermissionRule::new(PermissionAction::Write, PermissionPolicy::Deny),
    ];
    let budget = SubagentBudget {
        max_tokens: Some(request.report.max_tokens()),
        max_wall_clock_ms: Some(MAX_TIME_MS),
        ..Default::default()
    };
    let spec = SubagentSpec {
        id: format!("review-{}", request.id),
        name: format!("Review {role}"),
        description: format!("Code review {role} {}", request.id),
        system_prompt: request.system.clone(),
        allowed_tools: allowed_tools.clone(),
        provider: Some(request.model.provider.clone()),
        model: Some(request.model.model.clone()),
        permissions: permissions.clone(),
        budget,
        result_schema: schema,
        ignores_unknown_fields: true,
        isolated: false,
        source: None,
        source_path: None,
    };
    let child = (deps.run_child)(SubagentChildRequest {
        spec: Arc::new(spec),
        session_id: None,
        system_prompt: request.system.clone(),
        messages: vec![Message::user(request.prompt.clone())],
        allowed_tools,
        permissions,
        budget,
        parent_context: None,
        signal: request.signal.clone(),
        task_budget: None,
        parent_model: None,
        flash: false,
        clock: None,
        chat: None,
        on_event: request.on_event.clone(),
        parent_permissions: None,
        parent_approvals: None,
        approval_session_id: None,
        ignores_project_rules: true,
        reports_when_cut: true,
        permission_intent: None,
        parent_authorize: None,
        parent_folder: None,
    })
    .await;
    match child {
        Err(error) => failed(error.message),
        Ok(child) => {
            let data = match child.error {
                Some(error) => Err(error),
                None => parse_report(&child.text)
                    .ok_or_else(|| "The agent did not return a valid report.".to_owned()),
            };
            AgentResult {
                data,
                usage: child.usage,
            }
        }
    }
}

/// How many agents run at once: the session limit of the app, capped.
pub(crate) fn concurrency(deps: &ReviewDeps) -> usize {
    (deps.config)().max_concurrent.clamp(1, MAX_PARALLEL) as usize
}
