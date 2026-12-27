//! One schema-bound turn that puts a report into shape, with no workspace tools and no replay of
//! the work.

use std::collections::HashSet;
use std::sync::Arc;

use fl_base::Error;
use fl_base::json::{JsonObject, stringify};
use fl_context::{PROFILE_3, estimate_messages, estimate_tokens};
use fl_delegation::subagents::parse_subagent_result;
use fl_events::provider::{
    ModelEvent, ModelRequest, ProviderResponse, ReportedUsage, StopReason, ToolChoice, ToolSchema,
    response_of_error,
};
use fl_events::subagent::{SubagentChildResult, SubagentUsage};
use fl_events::{EventKind, Message, Usage, UsagePrice};
use fl_ports::{ModelProvider, PriceSource, SubagentChildRequest};
use fl_proto::reasoning_effort::ReasoningEffort;
use futures_util::StreamExt;
use serde_json::Value;

/// What the formatting turn works with.
pub struct ReportInput<'a> {
    pub request: &'a SubagentChildRequest,
    pub provider: Arc<dyn ModelProvider>,
    pub provider_id: String,
    pub model: String,
    pub reasoning: Option<ReasoningEffort>,
    pub variant: Option<String>,
    pub history: Vec<Message>,
    pub max_tokens: u64,
    pub price: UsagePrice,
    pub price_for: Option<PriceSource>,
    /// The budget ended the work, and one more answer may tell what came of it.
    pub cut: bool,
}

struct Turn<'a> {
    input: &'a ReportInput<'a>,
    route: (String, String),
    receipts: HashSet<String>,
    missing: bool,
}

impl Turn<'_> {
    fn emit(&self, kind: EventKind) {
        if let Some(on_event) = &self.input.request.on_event {
            on_event(kind);
        }
    }

    fn unavailable(&mut self, provider: String, model: String) {
        self.missing = true;
        if let Some(budget) = &self.input.request.task_budget {
            budget.unavailable();
        }
        self.emit(EventKind::UsageUnavailable {
            purpose: None,
            provider: Some(provider),
            model: Some(model),
        });
    }

    fn receipt(&mut self, response: ProviderResponse) {
        let key = response
            .attempt_id
            .clone()
            .or_else(|| response.request_id.clone())
            .unwrap_or_else(|| "unidentified".to_owned());
        if !self.receipts.insert(key) {
            return;
        }
        let missing = response.usage == ReportedUsage::Missing && response.requested != Some(false);
        let provider = response
            .provider
            .clone()
            .unwrap_or_else(|| self.route.0.clone());
        let model = response
            .model
            .clone()
            .unwrap_or_else(|| self.route.1.clone());
        self.emit(EventKind::ProviderResponse {
            response: Box::new(response),
        });
        if missing {
            self.unavailable(provider, model);
        }
    }

    fn price(&self, provider: &str, model: &str) -> Option<UsagePrice> {
        let input = self.input;
        input
            .price_for
            .as_ref()
            .and_then(|price| price(provider, model))
            .or_else(|| {
                (provider == input.provider_id && model == input.model).then(|| input.price.clone())
            })
    }
}

/// What a child whose budget is gone may still write as its report.
const CUT_REPORT_TOKENS: f64 = 8_000.0;

fn no_budget(input: &ReportInput, result: &SubagentChildResult, tokens: u64, output: f64) -> bool {
    let request = input.request;
    let Some(max) = request.budget.max_cost else {
        return false;
    };
    let estimate = (input.price)(&Usage {
        input: tokens,
        output: (input.max_tokens as f64).min(output) as u64,
        ..Usage::default()
    });
    let spent = result.usage.cost;
    estimate.is_some_and(|estimate| spent.unwrap_or(0.0) + estimate > max)
        || spent.is_some_and(|spent| spent >= max)
}

/// Asks once for the report in its schema when the answer of the child does not match it.
pub async fn format_subagent_report(
    input: ReportInput<'_>,
    mut result: SubagentChildResult,
) -> SubagentChildResult {
    let request = input.request;
    let Err(invalid) = parse_subagent_result(&request.spec, &result.text) else {
        result.error = result.error.filter(|_| !input.cut);
        return result;
    };
    if result.error.is_some() && !input.cut {
        return result;
    }
    let invalid = invalid.message;
    let schema: JsonObject = request
        .spec
        .result_schema
        .as_object()
        .cloned()
        .unwrap_or_default();
    let system = fl_base::prompt!("subagents/report.md", trim).into_owned();
    let mut messages = input.history.clone();
    messages.push(Message::user(invalid.clone()));
    let counted: Vec<Message> = messages
        .iter()
        .map(|message| match message {
            Message::User(user) => Message::user(user.content.clone()),
            other => other.clone(),
        })
        .collect();
    let prompt = format!("{system}{}", stringify(&Value::Object(schema.clone())));
    let input_tokens =
        estimate_messages(&counted, PROFILE_3).tokens + estimate_tokens(&prompt, PROFILE_3).tokens;
    let remaining = request
        .budget
        .max_tokens
        .map_or(f64::INFINITY, |max| max as f64)
        - result.usage.input
        - result.usage.output;
    let output = match input.cut {
        true => CUT_REPORT_TOKENS,
        false => remaining - input_tokens as f64,
    };
    let turns = result.turns.unwrap_or(0);
    if request
        .task_budget
        .as_ref()
        .is_some_and(|budget| budget.exhausted().is_some())
        || request.signal.is_aborted()
        || !input.cut
            && (request.budget.max_turns.is_some_and(|max| turns >= max)
                || remaining <= 0.0
                || output < 1.0
                || no_budget(&input, &result, input_tokens, output))
    {
        result.error = Some(format!("{invalid} No budget remains to format the report."));
        return result;
    }

    // A role with no model of its own thinks as hard as its caller.
    let inherited = request.parent_model.as_ref().filter(|parent| {
        (request.spec.model.is_none() && request.spec.provider.is_none())
            || (input.model == parent.model && input.provider_id == parent.provider)
    });
    let model_request = ModelRequest {
        model: input.model.clone(),
        system,
        messages: messages.into(),
        tools: vec![ToolSchema {
            name: "submit_report".to_owned(),
            description: "Submit the completed report without performing any additional work."
                .to_owned(),
            parameters: schema.into(),
            defer_loading: None,
        }]
        .into(),
        tool_choice: Some(ToolChoice::Required),
        max_tokens: (input.max_tokens as f64).min(output).max(1.0) as u64,
        reasoning: input
            .reasoning
            .or_else(|| inherited.and_then(|parent| parent.reasoning)),
        variant: input
            .variant
            .clone()
            .or_else(|| inherited.and_then(|parent| parent.variant.clone())),
        ..ModelRequest::default()
    };

    let mut turn = Turn {
        input: &input,
        route: (input.provider_id.clone(), input.model.clone()),
        receipts: HashSet::new(),
        missing: false,
    };
    let mut usage = Usage::default();
    let (mut reported, mut priced, mut cost) = (false, true, 0.0);
    let (mut report, mut calls, mut ended) = (None, 0, false);
    let mut failure: Option<Error> = None;
    let mut stream = input
        .provider
        .stream(model_request, request.signal.clone(), None);
    while let Some(event) = stream.next().await {
        match event {
            Ok(ModelEvent::Usage {
                provider,
                model,
                usage: told,
                ..
            }) => {
                reported = true;
                usage = usage.add(&told);
                let provider = provider.unwrap_or_else(|| turn.route.0.clone());
                let model = model.unwrap_or_else(|| turn.route.1.clone());
                let price = turn.price(&provider, &model);
                let charge = price.as_ref().and_then(|price| price(&told));
                priced &= charge.is_some();
                cost += charge.unwrap_or(0.0);
                if let Some(budget) = &request.task_budget {
                    budget.add(&told, price.as_ref());
                }
                turn.emit(EventKind::Usage {
                    usage: told,
                    purpose: None,
                    provider: Some(provider),
                    model: Some(model),
                    duration_ms: None,
                });
            }
            Ok(ModelEvent::ToolCall { name, args, .. }) => {
                calls += 1;
                if name == "submit_report" {
                    report = Some(args);
                }
            }
            Ok(ModelEvent::Route {
                provider, model, ..
            }) => turn.route = (provider, model),
            Ok(ModelEvent::Response { response }) => turn.receipt(*response),
            Ok(ModelEvent::Done { reason, response }) => {
                ended = reason != StopReason::MaxTokens;
                if let Some(response) = response {
                    turn.receipt(*response);
                }
            }
            Ok(_) => {}
            Err(error) => {
                if let Some(response) = response_of_error(&error)
                    && turn.receipts.is_empty()
                {
                    turn.receipt(response);
                }
                failure = Some(error);
                break;
            }
        }
    }
    // A stream that stops because the run does gives no error of its own.
    if failure.is_none() {
        failure = request.signal.check().err();
    }
    if !reported && turn.receipts.is_empty() {
        let (provider, model) = turn.route.clone();
        turn.unavailable(provider, model);
    }
    let mut total = SubagentUsage::from(&Usage::from(&result.usage).add(&usage));
    total.cost = result
        .usage
        .cost
        .filter(|_| reported && priced && !turn.missing)
        .map(|spent| spent + cost);
    if let Some(budget) = &request.task_budget
        && (reported || turn.missing)
    {
        turn.emit(EventKind::TaskBudget {
            budget: Box::new(budget.view()),
        });
    }
    if let Some(report) = report.filter(|_| calls == 1 && ended) {
        result.text = stringify(&report);
    }
    let problem = failure
        .or_else(|| parse_subagent_result(&request.spec, &result.text).err())
        .map(|error| error.message);
    result.usage = total;
    result.turns = Some(turns + 1);
    result.error = problem.map(|problem| format!("{invalid} Report formatting failed: {problem}"));
    result
}
