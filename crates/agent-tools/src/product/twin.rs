//! Twin's library of the person's rules, and the project dictionary.

use std::sync::Arc;

use fl_base::hash::uuid;
use fl_base::{Error, Result, utf16};
use fl_events::tool::UntrustedSource;
use fl_events::{Event, EventKind, ToolResult};
use fl_ports::{Tool, ToolContext, ToolRisk};
use fl_proto::actor::is_human;
use fl_proto::dictionary::{DictionarySnapshot, DictionarySource};
use fl_proto_services::twin::TwinSnapshot;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app_tool::{ok, text, tool};
use crate::chat::events;
use crate::host::AgentHost;

const ENTRY_LIMIT: usize = 50;

/// What the person typed in this chat: nothing an agent, Twin or the harness wrote.
fn person_words(events: &[Event]) -> impl Iterator<Item = &str> {
    events.iter().filter_map(|event| match &event.kind {
        EventKind::SessionStarted(started)
            if started.internal != Some(true)
                && started.continuation != Some(true)
                && is_human(started.actor) =>
        {
            Some(started.prompt.as_str())
        }
        EventKind::SteerApplied(steer) if is_human(steer.actor) => Some(steer.text.as_str()),
        _ => None,
    })
}

async fn twin(host: &AgentHost, command: &str, args: Value) -> Result<TwinSnapshot> {
    host.read(command, args, "twin").await
}

#[derive(Deserialize)]
struct List {
    query: Option<String>,
}

#[derive(Deserialize)]
struct Teach {
    rule: String,
    when: String,
}

#[derive(Deserialize)]
struct Forget {
    id: String,
}

#[derive(Deserialize)]
struct Term {
    term: String,
    meaning: String,
}

async fn list(host: Arc<AgentHost>, args: List, _: ToolContext) -> Result<ToolResult> {
    let snapshot = twin(&host, "twin.get", Value::Null).await?;
    let needle = args.query.map(|query| query.to_lowercase());
    let found: Vec<_> = snapshot
        .entries
        .iter()
        .map(|entry| &entry.candidate)
        .filter(|entry| {
            needle.as_deref().is_none_or(|needle| {
                format!("{} {} {}", entry.summary, entry.content, entry.applies_when)
                    .to_lowercase()
                    .contains(needle)
            })
        })
        .collect();
    let state = if snapshot.enabled { "on" } else { "off" };
    let mut lines = vec![format!("Twin is {state}. {} entries.", found.len())];
    lines.extend(found.iter().take(ENTRY_LIMIT).map(|entry| {
        let area = entry
            .area
            .as_ref()
            .map(|area| format!(", {}", area.area_type))
            .unwrap_or_default();
        format!(
            "- id: {}, {}{area}: {}. Applies when: {}",
            entry.id,
            entry.layer.as_str(),
            entry.summary,
            entry.applies_when
        )
    }));
    if found.len() > ENTRY_LIMIT {
        lines.push(format!(
            "And {} more. Narrow with query.",
            found.len() - ENTRY_LIMIT
        ));
    }
    ok(lines.join("\n"))
}

async fn teach(host: Arc<AgentHost>, args: Teach, context: ToolContext) -> Result<ToolResult> {
    let events = events(&host, context.owner_session()).await?;
    // Twin learns only from the person: a rule they did not say would put words in their mouth.
    if !person_words(&events).any(|words| words.contains(&args.rule)) {
        return Err(Error::invalid(
            "rule must be an exact quote from a message the user typed in this chat. Copy their words.",
        ));
    }
    let fields = json!({
        "summary": utf16::head(&args.rule, 300),
        "content": args.rule,
        "appliesWhen": args.when,
    });
    let off = if twin(&host, "twin.teach", fields).await?.enabled {
        ""
    } else {
        " Twin is off in this project, so it does not act on it until the user switches it on."
    };
    ok(format!("Twin saved the rule.{off}"))
}

async fn forget(host: Arc<AgentHost>, args: Forget, _: ToolContext) -> Result<ToolResult> {
    let snapshot = twin(&host, "twin.get", Value::Null).await?;
    let Some(entry) = snapshot
        .entries
        .iter()
        .find(|entry| entry.candidate.id == args.id)
    else {
        return Err(Error::invalid(
            "Twin has no entry with that id. Call twin_list_rules for the ids.",
        ));
    };
    let fields = json!({"id": args.id, "expectedRevision": entry.revision});
    twin(&host, "twin.forget", fields).await?;
    ok(format!("Twin forgot: {}", entry.candidate.summary))
}

async fn add_term(host: Arc<AgentHost>, args: Term, _: ToolContext) -> Result<ToolResult> {
    let dictionary: DictionarySnapshot = host
        .read("dictionary.list", Value::Null, "dictionary")
        .await?;
    let old = dictionary
        .entries
        .into_iter()
        .find(|entry| entry.source == Some(DictionarySource::Local) && entry.term == args.term);
    let updated = old.is_some();
    let mut entry = json!({"id": format!("term-{}", uuid()), "category": "general"});
    let mut revision = 0;
    if let Some(mut old) = old {
        revision = old.revision.unwrap_or_default();
        old.source = None;
        old.revision = None;
        entry = serde_json::to_value(old).map_err(|error| Error::internal(error.to_string()))?;
    }
    entry["term"] = args.term.as_str().into();
    entry["definition"] = args.meaning.into();
    let fields = json!({"entry": entry, "expectedRevision": revision});
    host.call("dictionary.save", fields).await?;
    let what = if updated { "Updated" } else { "Added" };
    ok(format!(
        "{what} \"{}\" in the project's local dictionary.",
        args.term
    ))
}

pub(super) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    Ok(vec![
        tool(host, fl_base::schema!("tools/twin_list_rules.json"), list)?
            .reads()
            .from(UntrustedSource::File, "Twin library")
            .shared(),
        tool(host, fl_base::schema!("tools/twin_teach.json"), teach)?
            .writes()
            .risky(|args| {
                Some(ToolRisk {
                    label: "Teach Twin a rule".to_owned(),
                    detail: format!(
                        "Saved to the Twin library for every project: \"{}\". Applies when: {}",
                        text(args, "rule"),
                        text(args, "when")
                    ),
                })
            })
            .shared(),
        tool(host, fl_base::schema!("tools/twin_forget.json"), forget)?
            .writes()
            .risky(|args| {
                Some(ToolRisk {
                    label: "Forget what Twin learned".to_owned(),
                    detail: format!(
                        "Entry {} is removed from the Twin library for every project.",
                        text(args, "id")
                    ),
                })
            })
            .shared(),
        tool(
            host,
            fl_base::schema!("tools/dictionary_add.json"),
            add_term,
        )?
        .writes()
        .trim(&["term", "meaning"])
        .shared(),
    ])
}
