//! Providers, their models and the services that Settings can try.

use fl_agent_services::tool_limits;
use fl_app_config::{
    ProviderTarget, WebSearchCheck, WebSearchTester, image_models, parse_provider_test_command,
    parse_web_search_test_command, run_web_search_test,
};
use fl_base::json::JsonObject;
use fl_base::{Abort, Error, Result};
use fl_config::Protocol;
use fl_ports::{ToolContext, ToolLimits};
use fl_proto::model_choice::ModelChoice;
use fl_provider_catalog::{
    DiscoverInput, GatewayDetectionOptions, catalog_status, discover_provider,
    inspect_provider_gateway, sync_catalog,
};
use fl_provider_runtime::invalidate_provider_authorization;
use fl_tool_util::ReadTracker;
use fl_tools_web::test_web_search_provider;
use serde_json::{Value, json};
use std::sync::Arc;

use super::Commands;
use super::chats::reasoning;

/// Runs the search of the "Test" button the way the web tool does, with nothing of a chat.
fn searcher(limits: ToolLimits) -> WebSearchTester {
    Arc::new(move |check: WebSearchCheck| {
        let mut context = ToolContext::new(
            "settings-test",
            &check.cwd,
            &check.cwd,
            limits,
            Arc::new(ReadTracker::new()),
            Abort::new(),
        );
        context.boundary.sandbox = check.sandbox;
        context.secrets = check.secrets.into();
        test_web_search_provider(check.provider, check.web_search, check.query, context)
    })
}

fn protocol(value: Option<&Value>) -> Result<Option<Protocol>> {
    match value.map(Value::as_str) {
        None | Some(Some("auto")) => Ok(None),
        Some(name) => {
            let known = Protocol::ALL.iter().copied();
            let found = known.into_iter().find(|item| Some(item.as_str()) == name);
            found.map(Some).ok_or_else(|| {
                let all: Vec<&str> = Protocol::ALL.iter().map(|item| item.as_str()).collect();
                Error::invalid(format!("protocol must be auto or {}", all.join(", ")))
            })
        }
    }
}

pub(super) fn add(commands: &mut Commands) {
    models(commands);
    connections(commands);
    commands.on("catalog.status", |rt, _| async move {
        Ok(json!({ "status": catalog_status(rt.app.cwd()).await }))
    });
    commands.on("catalog.sync", |rt, _| async move {
        Ok(json!({ "status": sync_catalog(rt.app.cwd()).await }))
    });
    commands.on("catalog.list", |rt, _| async move {
        Ok(json!({ "providers": rt.app.providers.catalog_list().await }))
    });
    commands.on("catalog.provider", |rt, input| async move {
        let id = input.required("id")?;
        let provider = rt.app.providers.catalog_provider(id).await;
        Ok(match provider {
            Some(provider) => json!({ "provider": provider }),
            None => json!({}),
        })
    });
    commands.on("images.models", |rt, input| async move {
        let config = rt.app.config();
        let result = image_models(&input.into_value(), &config, rt.app.cwd()).await?;
        Ok(json!({ "result": result }))
    });
    commands.on("websearch.test", |rt, input| async move {
        let fields: JsonObject = fl_base::json::from_value(input.into_value())?;
        let search = parse_web_search_test_command(&fields)?;
        let config = rt.app.config();
        let tester = searcher(tool_limits(&config));
        let result = run_web_search_test(search, &config, rt.app.cwd(), &tester).await?;
        Ok(json!({ "result": result }))
    });
}

fn models(commands: &mut Commands) {
    const MESSAGE: &str = "provider and model are required";
    commands.on("model.probe", |rt, input| async move {
        let provider = input.required_or("provider", MESSAGE)?;
        let model = input.required_or("model", MESSAGE)?;
        let result = rt.app.providers.probe_model(provider, model).await?;
        Ok(json!({ "result": result, "info": rt.app.info(None)? }))
    });
    commands.on("model.set", |rt, input| async move {
        let reasoning = reasoning(&input)?;
        let variant = match input.get("variant") {
            None => None,
            Some(Value::String(variant)) => Some(variant.clone()).filter(|v| !v.is_empty()),
            Some(_) => return Err(Error::invalid("variant is invalid")),
        };
        let session_id = input.optional_id("sessionId")?.map(str::to_owned);
        let choice = ModelChoice {
            provider: input.required_or("provider", MESSAGE)?.to_owned(),
            model: input.required_or("model", MESSAGE)?.to_owned(),
            reasoning,
            variant,
        };
        Ok(json!({ "info": rt.app.set_model(choice, session_id).await? }))
    });
    commands.on("model.metadata", |rt, input| async move {
        let mut fields: JsonObject = fl_base::json::from_value(input.into_value())?;
        let refresh = match fields.shift_remove("refresh") {
            None => false,
            Some(Value::Bool(refresh)) => refresh,
            Some(_) => return Err(Error::invalid("refresh must be a boolean")),
        };
        let test = parse_provider_test_command(&fields)?;
        let target = ProviderTarget {
            provider_id: test.provider_id,
            draft_token: test.draft_token,
        };
        let providers = &rt.app.providers;
        let result = providers
            .model_metadata(&target, &test.model, refresh)
            .await?;
        Ok(json!({ "result": result }))
    });
}

fn connections(commands: &mut Commands) {
    commands.on("provider.actualize", |rt, input| async move {
        let id = input.required("id")?;
        let result = rt.app.providers.actualize_provider(id).await?;
        let info = serde_json::to_value(rt.app.info(None)?)?;
        let mut result = serde_json::to_value(result)?;
        result["info"] = info.clone();
        Ok(json!({ "result": result, "info": info }))
    });
    commands.on("provider.inspect", |_, input| async move {
        let url = input.required("baseUrl")?.trim().to_owned();
        let result = inspect_provider_gateway(&url, GatewayDetectionOptions::default()).await;
        Ok(json!({ "result": result }))
    });
    commands.on("provider.discover", |rt, input| async move {
        let api_key = input.get("apiKey").and_then(Value::as_str);
        let discover = DiscoverInput {
            protocol: protocol(input.get("protocol"))?,
            base_url: input.required("baseUrl")?.trim().to_owned(),
            api_key: api_key.filter(|key| !key.is_empty()).map(str::to_owned),
            headers: input
                .headers("headers")
                .unwrap_or_default()
                .into_iter()
                .collect(),
            proxy: None,
            transport_timeout_ms: None,
            transport_idle_timeout_ms: None,
            signal: Abort::new(),
        };
        let result = discover_provider(rt.app.cwd(), discover).await?;
        Ok(json!({ "result": result }))
    });
    commands.on("provider.draft", |rt, input| async move {
        let provider = input
            .get("provider")
            .filter(|provider| provider.is_object());
        let provider = provider.ok_or_else(|| Error::invalid("provider is required"))?;
        let id = input.get("providerId").and_then(Value::as_str);
        let id = id.filter(|id| !id.is_empty());
        let token = rt.app.providers.register_draft(provider.clone(), id)?;
        Ok(json!({ "result": { "draftToken": token } }))
    });
    commands.on("provider.test", |rt, input| async move {
        let fields: JsonObject = fl_base::json::from_value(input.into_value())?;
        let test = parse_provider_test_command(&fields)?;
        let target = ProviderTarget {
            provider_id: test.provider_id,
            draft_token: test.draft_token,
        };
        Ok(json!({ "result": rt.app.providers.test(&target, &test.model).await? }))
    });
    commands.on("provider.reauthorize", |rt, input| async move {
        let (id, model) = (input.required("id")?, input.required("model")?);
        let config = rt.app.config();
        let provider = config.providers.get(id);
        if !provider.is_some_and(|provider| provider.models.contains_key(model)) {
            return Err(Error::invalid("Unknown provider or model"));
        }
        invalidate_provider_authorization(id);
        let target = ProviderTarget {
            provider_id: Some(id.to_owned()),
            draft_token: None,
        };
        Ok(json!({ "result": rt.app.providers.test(&target, model).await? }))
    });
}
