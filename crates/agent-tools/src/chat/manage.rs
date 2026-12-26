//! Rename, fork, export, delete a chat and switch its model.

use std::sync::Arc;

use fl_base::Result;
use fl_base::json::js_number;
use fl_base::markdown::markdown_value;
use fl_base::redact::redact;
use fl_config::{ModelConfig, model_of, parse_address};
use fl_events::ToolResult;
use fl_events::storage::SessionSummary;
use fl_ports::{Tool, ToolContext, ToolRisk};
use serde::Deserialize;
use serde_json::{Value, json};

use super::history::{Choice, spent};
use super::{config, events, existing};
use crate::app_tool::{fail, ok, text, tool};
use crate::host::AgentHost;

fn price(model: Option<&ModelConfig>) -> Option<String> {
    let cost = model?.cost.as_ref()?;
    Some(format!(
        "${} in, ${} out per million tokens",
        js_number(cost.input),
        js_number(cost.output)
    ))
}

fn delete_key(ids: &[&str]) -> String {
    let mut sorted = ids.to_vec();
    sorted.sort_unstable();
    sorted.join("\n")
}

/// `risk` sees only the arguments, so the offer also remembers which chat asked.
fn switch_key(chat: &str, model: &str) -> String {
    format!("{chat}\n{model}")
}

fn target(chat_id: Option<String>, context: &ToolContext) -> String {
    chat_id.unwrap_or_else(|| context.owner_session().to_owned())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rename {
    chat_id: Option<String>,
    title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fork {
    chat_id: Option<String>,
    at_message: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Export {
    chat_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Delete {
    chat_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SwitchModel {
    chat_id: Option<String>,
    model: String,
    reasoning: Option<String>,
}

#[derive(Deserialize)]
struct Exported {
    path: String,
}

async fn delete(host: Arc<AgentHost>, args: Delete, context: ToolContext) -> Result<ToolResult> {
    let ids: Vec<&str> = args.chat_ids.iter().map(String::as_str).collect();
    let current = context.owner_session();
    if ids
        .iter()
        .any(|id| *id == current || *id == &*context.session_id)
    {
        return fail("This chat cannot delete itself. Leave its id out; nothing was deleted.");
    }
    let key = delete_key(&ids);
    if host.deletions.take(&key).is_none() {
        let mut planned: Vec<SessionSummary> = Vec::new();
        for id in &ids {
            planned.push(existing(&host, id).await?);
        }
        let listed: Vec<_> = planned
            .iter()
            .map(|chat| format!("- {}: {}", chat.id, markdown_value(&redact(&chat.title))))
            .collect();
        host.deletions.offer(key, planned);
        return ok(format!(
            "Nothing is deleted yet. These chats would move to the trash:\n{}\n\nCall chat_delete again with the same chatIds to do it; the user is asked with these titles.",
            listed.join("\n")
        ));
    }
    let mut lines = Vec::new();
    let mut failed = false;
    let mut done: Vec<&str> = Vec::new();
    for id in ids {
        if done.contains(&id) {
            continue;
        }
        done.push(id);
        context.signal.check()?;
        match host
            .call("sessions.delete", json!({"id": id, "confirm": true}))
            .await
        {
            Ok(_) => lines.push(format!("- {id}: moved to the trash")),
            Err(error) => {
                failed = true;
                lines.push(format!("- {id}: kept, {}", redact(&error.message)));
            }
        }
    }
    let mut result = ToolResult::ok(lines.join("\n"));
    result.ok = !failed;
    Ok(result)
}

async fn switch(
    host: Arc<AgentHost>,
    args: SwitchModel,
    context: ToolContext,
) -> Result<ToolResult> {
    let caller = context.owner_session().to_owned();
    let key = switch_key(args.chat_id.as_deref().unwrap_or_default(), &args.model);
    let id = target(args.chat_id, &context);
    let current = config(&host).await?;
    let found = parse_address(&current, &args.model).and_then(|(provider, model)| {
        let next = model_of(&current, provider, model)?;
        Some((provider.to_owned(), model.to_owned(), next))
    });
    let Some((provider, model, next)) = found else {
        return fail(format!(
            "{} is not a connected model. Addresses are provider/model; a chat that has the `chats` tool lists them with its operation models.",
            args.model
        ));
    };
    existing(&host, &id).await?;
    let before = spent(&events(&host, &id).await?)
        .choice
        .unwrap_or_else(|| Choice {
            provider: current.provider.clone(),
            model: current.model.clone(),
        });
    let old = model_of(&current, &before.provider, &before.model);
    let dearer = match (old.and_then(|old| old.cost.as_ref()), next.cost.as_ref()) {
        (Some(old), Some(new)) => new.input > old.input || new.output > old.output,
        _ => false,
    };
    if dearer
        && host
            .switches
            .take_if(&key, |(owner, _)| *owner == caller)
            .is_none()
    {
        let detail = format!(
            "{} costs {}; {}/{} costs {}.",
            args.model,
            price(Some(next)).unwrap_or_default(),
            before.provider,
            before.model,
            price(old).unwrap_or_default()
        );
        let output = format!(
            "The model is not switched yet. {detail} Call chat_change_model again with the same arguments to switch; the user is asked to confirm."
        );
        host.switches.offer(key, (caller, detail));
        return ok(output);
    }
    let mut fields = json!({"sessionId": id, "provider": provider, "model": model});
    if let Some(reasoning) = &args.reasoning {
        fields["reasoning"] = reasoning.as_str().into();
    }
    host.call("model.set", fields).await?;
    let reasoning = args
        .reasoning
        .map(|reasoning| format!(" with {reasoning} reasoning"))
        .unwrap_or_default();
    let cost = price(Some(next))
        .map(|cost| format!(" Price: {cost}."))
        .unwrap_or_default();
    ok(format!(
        "Chat {id} uses {}{reasoning} from its next turn.{cost}",
        args.model
    ))
}

pub(super) fn tools(host: &Arc<AgentHost>) -> Result<Vec<Arc<dyn Tool>>> {
    let deletions = host.clone();
    let switches = host.clone();
    Ok(vec![
        tool(host, fl_base::schema!("tools/chat_rename.json"), |host, args: Rename, context| async move {
            let id = target(args.chat_id, &context);
            let session: SessionSummary = host
                .read("sessions.rename", json!({"id": id, "title": args.title}), "session")
                .await?;
            ok(format!("Renamed chat {id} to {}.", markdown_value(&session.title)))
        })?
        .writes()
        .shared(),
        tool(host, fl_base::schema!("tools/chat_fork.json"), |host, args: Fork, context| async move {
            let id = target(args.chat_id, &context);
            let mut fields = json!({"id": id});
            if let Some(message) = args.at_message {
                fields["message"] = message.into();
            }
            let session: SessionSummary = host.read("sessions.fork", fields, "session").await?;
            ok(format!(
                "Forked chat {id}.\n- chatId: {}\n- title: {}\n\nThe original is unchanged.",
                session.id,
                markdown_value(&redact(&session.title))
            ))
        })?
        .writes()
        .shared(),
        tool(host, fl_base::schema!("tools/chat_export.json"), |host, args: Export, context| async move {
            let id = target(args.chat_id, &context);
            let exported: Exported = host
                .read("sessions.export", json!({"id": id}), "exported")
                .await?;
            ok(format!(
                "Exported chat {id} to {}. It holds one JSON event per line; attachments are copied next to it.",
                markdown_value(&exported.path)
            ))
        })?
        .writes()
        .shared(),
        tool(host, fl_base::schema!("tools/chat_delete.json"), delete)?
            .writes()
            .risky(move |args| {
                let ids: Vec<&str> = args["chatIds"]
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                let planned = deletions.deletions.name(&delete_key(&ids))?;
                let titles: Vec<_> = planned
                    .iter()
                    .map(|chat| format!("\"{}\"", redact(&chat.title)))
                    .collect();
                Some(ToolRisk {
                    label: "Delete chats".to_owned(),
                    detail: format!("Moves to the trash: {}", titles.join(", ")),
                })
            })
            .shared(),
        tool(host, fl_base::schema!("tools/chat_change_model.json"), switch)?
            .writes()
            .risky(move |args| {
                let key = switch_key(text(args, "chatId"), text(args, "model"));
                let (_, detail) = switches.switches.name(&key)?;
                Some(ToolRisk {
                    label: "Switch to a more expensive model".to_owned(),
                    detail,
                })
            })
            .shared(),
    ])
}
