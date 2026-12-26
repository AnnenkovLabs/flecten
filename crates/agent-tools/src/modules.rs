//! The module catalog: search it, offer modules as cards, install one from a folder.

use std::sync::Arc;
use std::time::Duration;

use fl_base::Result;
use fl_base::redact::redact;
use fl_events::approval::PermissionAction;
use fl_events::tool::UntrustedSource;
use fl_ports::{Tool, ToolFailureKind, ToolRisk, tool_failure};
use fl_proto::module_marketplace::MarketplaceState;
use fl_proto::modules::ModuleState;
use fl_proto_services::agent_cards::{AgentCard, ModuleCardItem};
use fl_tool_util::resolve_tool_path;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::json;

use crate::app_tool::{ok, text, tool};
use crate::cards::card;
use crate::host::AgentHost;

const RESULTS: usize = 20;
const LONG: Duration = Duration::from_secs(60);
const NO_CATALOG: &str = "No module is installed and no catalog lists one. The bundled catalog is empty. The user adds a catalog in Settings > Modules > Marketplace > Catalog sources (an HTTPS URL).";

struct Listed {
    item: ModuleCardItem,
    installed: bool,
    enabled: bool,
}

struct Catalog {
    modules: IndexMap<String, Listed>,
    errors: Vec<(String, String)>,
}

/// Catalog entries and installed modules under one id; the first catalog that lists an id wins.
async fn list(host: &AgentHost) -> Result<Catalog> {
    let mut reply = host
        .call("modules.marketplace", json!({"action": "list"}))
        .await?;
    let read = |error: serde_json::Error| fl_base::Error::internal(error.to_string());
    let market: MarketplaceState =
        fl_base::json::from_value(reply.remove("moduleMarketplace").unwrap_or_default())
            .map_err(read)?;
    let state: ModuleState =
        fl_base::json::from_value(reply.remove("moduleState").unwrap_or_default()).map_err(read)?;
    let mut modules = IndexMap::new();
    for entry in market.entries {
        modules.entry(entry.name.clone()).or_insert(Listed {
            item: ModuleCardItem {
                name: entry.name,
                title: entry.title,
                publisher: entry.publisher,
                description: entry.description,
                category: Some(entry.category),
                source: Some(entry.source),
            },
            installed: false,
            enabled: false,
        });
    }
    for module in state.modules {
        let listed = modules
            .entry(module.name.clone())
            .or_insert_with(|| Listed {
                item: ModuleCardItem {
                    name: module.name.clone(),
                    title: module.name,
                    publisher: String::new(),
                    description: module.description,
                    category: None,
                    source: None,
                },
                installed: false,
                enabled: false,
            });
        listed.installed = true;
        listed.enabled = module.enabled;
    }
    let errors = market
        .errors
        .into_iter()
        .map(|error| (error.source, error.message));
    Ok(Catalog {
        modules,
        errors: errors.collect(),
    })
}

fn describe(module: &Listed) -> String {
    let item = &module.item;
    let mut lines = vec![
        format!("- id: {}", item.name),
        format!("  title: {}", item.title),
    ];
    if !item.publisher.is_empty() {
        lines.push(format!("  publisher: {}", item.publisher));
    }
    lines.push(format!(
        "  description: {}",
        item.description.replace('\n', " ")
    ));
    lines.push(format!("  installed: {}", module.installed));
    lines.push(format!("  enabled: {}", module.enabled));
    lines.join("\n")
}

fn search(catalog: &Catalog, query: &str) -> String {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split(' ').filter(|word| !word.is_empty()).collect();
    let mut found: Vec<(usize, &Listed)> = catalog
        .modules
        .values()
        .map(|module| {
            let item = &module.item;
            let text = format!(
                "{} {} {} {}",
                item.name, item.title, item.publisher, item.description
            )
            .to_lowercase();
            (
                words.iter().filter(|word| text.contains(**word)).count(),
                module,
            )
        })
        .filter(|(hits, _)| words.is_empty() || *hits > 0)
        .collect();
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    found.truncate(RESULTS);
    let mut output = vec![if !found.is_empty() {
        let lines: Vec<_> = found.iter().map(|(_, module)| describe(module)).collect();
        lines.join("\n")
    } else if !catalog.modules.is_empty() {
        "No module matches. Search with other words, or with an empty query to list all.".to_owned()
    } else {
        NO_CATALOG.to_owned()
    }];
    let failed = catalog.errors.iter();
    output.extend(
        failed.map(|(source, message)| format!("Catalog {source} did not load: {message}")),
    );
    output.join("\n")
}

#[derive(Deserialize)]
struct Query {
    query: String,
}

#[derive(Deserialize)]
struct Suggest {
    modules: Vec<String>,
    reason: String,
}

#[derive(Deserialize)]
struct Install {
    path: String,
}

pub(crate) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(host, fl_base::schema!("tools/module_search.json"), |host, args: Query, _| async move {
            let catalog = list(&host).await?;
            ok(redact(&search(&catalog, &args.query)))
        })?
        .limit(LONG)
        .from(UntrustedSource::Web, "module catalog")
        .shared(),
        tool(host, fl_base::schema!("tools/module_suggest.json"), |host, args: Suggest, _| async move {
            let catalog = list(&host).await?;
            let unknown: Vec<&str> = args
                .modules
                .iter()
                .filter(|id| !catalog.modules.contains_key(*id))
                .map(String::as_str)
                .collect();
            if !unknown.is_empty() {
                return Err(tool_failure(
                    ToolFailureKind::Validation,
                    &format!(
                        "Unknown module id: {}. Call module_search and use its ids.",
                        unknown.join(", ")
                    ),
                ));
            }
            let mut chosen: Vec<ModuleCardItem> = Vec::new();
            for id in &args.modules {
                if let Some(module) = catalog.modules.get(id)
                    && !chosen.iter().any(|item| item.name == *id)
                {
                    chosen.push(module.item.clone());
                }
            }
            let names: Vec<_> = chosen.iter().map(|item| item.name.as_str()).collect();
            card(
                format!(
                    "The user now sees a card for {}. Continue the task.",
                    names.join(", ")
                ),
                &AgentCard::ModuleCards {
                    reason: Some(redact(&args.reason).into_owned()),
                    modules: chosen,
                },
            )
        })?
        .limit(LONG)
        .trim(&["reason"])
        .shared(),
        tool(host, fl_base::schema!("tools/module_install_folder.json"), |host, args: Install, context| async move {
            let path = resolve_tool_path(&context.cwd, &args.path);
            // Checks the folder before anything is copied and names the module.
            let name = host.ports.modules.module_name(&path).await?;
            let state: ModuleState = host
                .read(
                    "modules.change",
                    json!({"operation": "install", "path": path.to_string_lossy()}),
                    "moduleState",
                )
                .await?;
            let Some(installed) = state.modules.into_iter().find(|module| module.name == name)
            else {
                return Err(fl_base::Error::internal(format!(
                    "Module {name} was copied but did not load. Check its files."
                )));
            };
            let output = format!(
                "Installed {} {}. It is off until the user trusts and turns it on in Settings > Modules; the card opens it.",
                installed.name, installed.version
            );
            let item = ModuleCardItem {
                name: installed.name.clone(),
                title: installed.name,
                publisher: String::new(),
                description: installed.description,
                category: None,
                source: None,
            };
            card(output, &AgentCard::ModuleCards {
                reason: None,
                modules: vec![item],
            })
        })?
        .needs(PermissionAction::Write)
        .risky(|args| {
            Some(ToolRisk {
                label: "Install module".to_owned(),
                detail: text(args, "path").to_owned(),
            })
        })
        .limit(LONG)
        .shared(),
    ])
}
