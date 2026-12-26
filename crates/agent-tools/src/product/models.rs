//! `models_list` and `provider_test`.

use std::sync::Arc;
use std::time::Duration;

use fl_base::json::js_number;
use fl_base::redact::redact;
use fl_base::{Error, Result};
use fl_config::{ModelConfig, reasoning_levels, reasoning_mode};
use fl_events::ToolResult;
use fl_events::approval::PermissionAction;
use fl_ports::{Tool, ToolContext};
use fl_proto::vision::has_vision;
use serde::Deserialize;
use serde_json::json;

use super::app_info::{Provider, settings};
use crate::app_tool::{ok, tool};
use crate::host::AgentHost;

const MODEL_LIMIT: usize = 60;

struct Model<'a> {
    provider: &'a Provider,
    model: &'a str,
    definition: &'a ModelConfig,
    address: String,
}

fn models_of<'a>(providers: impl Iterator<Item = &'a Provider>) -> Vec<Model<'a>> {
    providers
        .flat_map(|provider| {
            provider
                .models
                .iter()
                .filter(|(_, definition)| definition.disabled != Some(true))
                .map(move |(model, definition)| Model {
                    provider,
                    model,
                    definition,
                    address: format!("{}/{model}", provider.id),
                })
        })
        .collect()
}

#[derive(Deserialize)]
struct Query {
    query: Option<String>,
}

#[derive(Deserialize)]
struct Test {
    model: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    ok: bool,
    #[serde(default)]
    latency_ms: f64,
    error_kind: Option<String>,
    status: Option<u16>,
    #[serde(default)]
    message: String,
}

async fn models(host: Arc<AgentHost>, args: Query, _: ToolContext) -> Result<ToolResult> {
    let info = settings(&host).await?.info;
    let needle = args.query.map(|query| query.to_lowercase());
    let mut found = models_of(info.providers.iter().filter(|provider| provider.usable()));
    found.retain(|entry| {
        needle
            .as_deref()
            .is_none_or(|needle| entry.address.to_lowercase().contains(needle))
    });
    let mut lines = vec![format!("# Connected models ({})", found.len())];
    lines.extend(found.iter().take(MODEL_LIMIT).map(|entry| {
        let definition = entry.definition;
        let levels = if reasoning_mode(Some(definition)).as_str() == "effort" {
            reasoning_levels(Some(definition))
        } else {
            Vec::new()
        };
        let context = definition
            .context
            .map_or_else(|| "unknown".to_owned(), |context| context.to_string());
        let price = definition.cost.as_ref().map_or_else(
            || "unknown".to_owned(),
            |cost| {
                format!(
                    "${} in, ${} out per million tokens",
                    js_number(cost.input),
                    js_number(cost.output)
                )
            },
        );
        let pictures = if has_vision(
            definition.vision,
            definition
                .modalities
                .as_ref()
                .and_then(|modalities| modalities.input.as_deref()),
        ) {
            "yes"
        } else {
            "no"
        };
        let effort = if levels.is_empty() {
            String::new()
        } else {
            let levels: Vec<_> = levels.iter().map(|level| level.as_str()).collect();
            format!(", effort {}", levels.join(", "))
        };
        format!(
            "- {}: context {context}, price {price}, pictures {pictures}{effort}",
            entry.address
        )
    }));
    if found.len() > MODEL_LIMIT {
        lines.push(format!(
            "And {} more. Narrow the list with query.",
            found.len() - MODEL_LIMIT
        ));
    }
    lines.push(
        "Notes on which model suits which work are in the description of the chats tool."
            .to_owned(),
    );
    ok(lines.join("\n"))
}

fn reason(outcome: &Outcome) -> &'static str {
    let kind = outcome.error_kind.as_deref().unwrap_or_default();
    match (kind, outcome.status) {
        ("missing_api_key", _) => {
            "There is no API key for this provider. The user adds it in Settings, page \"providers\"."
        }
        (_, Some(401 | 403)) => {
            "The provider refused the key or the account. Check it in Settings, page \"providers\"."
        }
        (_, Some(404)) => "The provider does not know this model or address.",
        (kind, status) if status == Some(429) || kind == "provider_limit" => {
            "The account hit a rate or usage limit. It works again when the limit resets."
        }
        (_, Some(500..)) => "The provider has trouble on its side. Try later.",
        (kind, _) if kind.starts_with("transport_") => {
            "The provider could not be reached. Check the network and the base URL."
        }
        _ => "The request failed.",
    }
}

async fn test(host: Arc<AgentHost>, args: Test, _: ToolContext) -> Result<ToolResult> {
    let info = settings(&host).await?.info;
    let model = args.model;
    let all = models_of(info.providers.iter());
    let mut matches: Vec<_> = all.iter().filter(|entry| entry.address == model).collect();
    if matches.is_empty() {
        matches = all.iter().filter(|entry| entry.model == model).collect();
    }
    let found = match matches.as_slice() {
        [found] => *found,
        [] => {
            return Err(Error::invalid(format!(
                "No configured model is called {model}. Call models_list for the names."
            )));
        }
        several => {
            let names: Vec<_> = several.iter().map(|entry| entry.address.as_str()).collect();
            return Err(Error::invalid(format!(
                "Several providers have {model}. Name it as one of: {}.",
                names.join(", ")
            )));
        }
    };
    let fields = json!({"providerId": found.provider.id, "model": found.model});
    let outcome: Outcome = host.read("provider.test", fields, "result").await?;
    if outcome.ok {
        return ok(format!(
            "{} answered in {} ms.",
            found.address,
            js_number(outcome.latency_ms)
        ));
    }
    ok(format!(
        "{} did not answer. {} Provider message: {}",
        found.address,
        reason(&outcome),
        redact(&outcome.message)
    ))
}

pub(super) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(host, fl_base::schema!("tools/models_list.json"), models)?
            .reads()
            .shared(),
        tool(host, fl_base::schema!("tools/provider_test.json"), test)?
            .needs(PermissionAction::Network)
            .limit(Duration::from_secs(60))
            .shared(),
    ])
}
