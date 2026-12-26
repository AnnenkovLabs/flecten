//! `settings_read` and `settings_change`.

use std::sync::Arc;

use fl_base::redact::redact;
use fl_base::{Error, Result};
use fl_ports::{Tool, ToolRisk};
use serde::Deserialize;
use serde_json::{Value, json};

use super::change::{Change, allowed, changed, current, plain, requested};
use super::settable::{SECTIONS, SETTABLE, find};
use crate::app_tool::{ok, text, tool};
use crate::host::AgentHost;

const PROTECTED: &str = "Only the person changes these, in Settings: access mode and permissions and sandbox and trust (page permissions), hooks (page hooks), MCP servers (page mcp), modules (page modules), provider keys and addresses (page providers).";

fn section_text(config: &Value, section: &str) -> String {
    let mut lines = vec![format!("## {section}")];
    for setting in SETTABLE.iter().filter(|setting| setting.section == section) {
        lines.push(format!(
            "- {}: {} ({}; allowed: {})",
            setting.key,
            current(config, setting),
            setting.about,
            allowed(setting)
        ));
    }
    if section == "models" {
        lines.push(String::new());
        lines.push("Configured models:".to_owned());
        let providers = config["providers"].as_object().into_iter().flatten();
        for (id, provider) in providers {
            let models: Vec<&str> = provider["models"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, model)| model["disabled"] != true)
                .map(|(name, _)| name.as_str())
                .collect();
            let models = models.join(", ");
            let models = if models.is_empty() {
                "no models listed"
            } else {
                &models
            };
            lines.push(format!("- {id}: {models}"));
        }
    }
    lines.join("\n")
}

async fn config(host: &AgentHost) -> Result<Value> {
    let mut reply = host.call("settings.get", Value::Null).await?;
    reply
        .get_mut("settings")
        .and_then(|settings| settings.get_mut("config"))
        .map(Value::take)
        .filter(Value::is_object)
        .ok_or_else(|| Error::internal("Flecten returned no settings."))
}

#[derive(Deserialize)]
struct Read {
    section: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Set {
    setting: String,
    current_value: String,
    value: Option<Value>,
    provider: Option<String>,
    model: Option<String>,
}

fn change_of(value: Option<&Value>, provider: Option<String>, model: Option<String>) -> Change {
    Change {
        // A number or flag sent as such means the same as its text.
        value: value.filter(|value| !value.is_null()).map(plain),
        provider,
        model,
    }
}

fn change_risk(args: &Value) -> Option<ToolRisk> {
    let key = text(args, "setting");
    let field = |name: &str| args.get(name).and_then(Value::as_str).map(str::to_owned);
    let change = change_of(args.get("value"), field("provider"), field("model"));
    let next = find(key).map_or_else(String::new, |setting| requested(setting, &change));
    Some(ToolRisk {
        label: format!("Change the setting {key}"),
        detail: format!("{key}: from {} to {next}", text(args, "currentValue")),
    })
}

pub(super) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(
            host,
            fl_base::schema!("tools/settings_read.json"),
            |host, args: Read, _| async move {
                let values = config(&host).await?;
                let mut parts: Vec<String> = SECTIONS
                    .iter()
                    .filter(|section| args.section.as_deref().is_none_or(|one| one == **section))
                    .map(|section| section_text(&values, section))
                    .collect();
                parts.push(PROTECTED.to_owned());
                ok(redact(&parts.join("\n\n")))
            },
        )?
        .reads()
        .shared(),
        tool(
            host,
            fl_base::schema!("tools/settings_change.json"),
            |host, args: Set, _| async move {
                let Some(setting) = find(&args.setting) else {
                    return Err(Error::invalid(format!(
                        "{} cannot be set here. {PROTECTED}",
                        args.setting
                    )));
                };
                let before = config(&host).await?;
                let actual = current(&before, setting);
                // The confirmation the person saw named the old value, so it has to be true.
                if actual != args.current_value {
                    return Err(Error::invalid(format!(
                        "{} is {actual}, not {}. Call again with that.",
                        args.setting, args.current_value
                    )));
                }
                let change = change_of(args.value.as_ref(), args.provider, args.model);
                let next = changed(&before, setting, &change)?;
                host.call("settings.save", json!({"config": next, "baseline": before}))
                    .await?;
                let after = current(&config(&host).await?, setting);
                ok(format!(
                    "{} changed from {actual} to {after}.",
                    args.setting
                ))
            },
        )?
        .writes()
        .risky(change_risk)
        .shared(),
    ])
}
