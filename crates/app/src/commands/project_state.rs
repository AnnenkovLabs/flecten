//! Status, trust, settings, diagnostics and the accounts of ChatGPT.

use fl_base::Error;
use fl_base::json::JsonObject;
use fl_config::config_path;
use fl_events::{Command, RoutedCommand};
use fl_ports::{CommandInput, CommandReply};
use fl_proto::access_mode::AccessMode;
use fl_proto::agent_ui::AgentUiResult;
use fl_proto::chatgpt::ChatGptPriority;
use fl_proto::dictionary::{DictionaryDelete, DictionaryWrite};
use serde_json::{Value, json};

use super::hook_test::test_hook;
use super::project_list::project_list;
use super::{Commands, field, read};
use crate::service::SettingsDraft;

pub(super) fn add(commands: &mut Commands) {
    // The status that follows every greeting is the answer.
    commands.on("hello", |_, _| async { Ok(Value::Null) });
    commands.on("status", |rt, input| async move {
        let Some(id) = input.optional_id("sessionId")? else {
            return Ok(Value::Null);
        };
        let status = RoutedCommand {
            session_id: Some(id.to_owned()),
            command: Command::Status,
        };
        let state = json_of(rt.app.pool.send(status).await?);
        Ok(json!({ "state": state, "info": rt.app.info(Some(id))? }))
    });
    commands.on("agent.ui.result", |rt, input| async move {
        let result = input.get("result").cloned().unwrap_or_default();
        fl_ports::CommandBus::answer(&*rt.app.agent_host, read::<AgentUiResult>(result)?);
        Ok(json!({}))
    });
    commands.on("projects.list", |rt, _| async move {
        Ok(json!({ "projects": project_list(&rt.app).await? }))
    });
    commands.on("trust.accept", |rt, _| async move {
        Ok(json!({ "info": rt.app.set_trust(true).await? }))
    });
    commands.on("trust.reject", |rt, _| async move {
        Ok(json!({ "info": rt.app.set_trust(false).await? }))
    });
    commands.on("access.set", |rt, input| async move {
        let mode: Option<AccessMode> = field(&input, "mode")?;
        let mode = mode.ok_or_else(|| Error::invalid("mode is required"))?;
        let info = rt.app.set_access_mode(mode.as_str().to_owned()).await?;
        Ok(json!({ "info": info }))
    });
    commands.on("settings.get", |rt, _| async move {
        let mut settings = rt.app.settings()?;
        settings["info"]["telemetry"] = serde_json::to_value(rt.telemetry.status())?;
        Ok(json!({ "settings": settings }))
    });
    commands.on("settings.save", |rt, input| async move {
        let config = input.get("config").filter(|config| config.is_object());
        let draft = SettingsDraft {
            config: config
                .cloned()
                .ok_or_else(|| Error::invalid("config is required"))?,
            baseline: input.get("baseline").cloned(),
            clear: input.strings("clearApiKeys"),
        };
        Ok(json!({ "info": rt.app.save_settings(draft).await? }))
    });
    commands.on("hooks.test", |rt, input| async move {
        let state = &rt.app.state;
        if !state.trusted() {
            return Err(Error::invalid("Accept project trust before running hooks"));
        }
        let result = test_hook(rt.app.cwd(), &rt.app.config(), input).await?;
        Ok(json!({ "hookTest": result }))
    });
    commands.on("diagnostics.export", |rt, _| async move {
        let path = config_path(rt.app.cwd(), None);
        let bundle = rt.app.diagnostics.bundle(&rt.app.config(), &path).await?;
        Ok(json!({ "diagnostics": { "path": bundle.path, "report": bundle.report } }))
    });
    telemetry(commands);
    chatgpt(commands);
    dictionary(commands);
    twin(commands);
}

/// The record a command of a chat answers.
pub(crate) fn json_of(reply: CommandReply) -> Value {
    match reply {
        CommandReply::Json(value) => value,
        CommandReply::Run(_) | CommandReply::Duplicate => json!({}),
    }
}

fn telemetry(commands: &mut Commands) {
    commands.on("telemetry.rotate", |rt, _| async move {
        Ok(json!({ "telemetry": rt.telemetry.rotate_id()? }))
    });
    commands.on("telemetry.send", |rt, _| async move {
        rt.telemetry.send_manual().await?;
        Ok(json!({}))
    });
    commands.on("telemetry.track", |rt, input| async move {
        let has_request = input.request_id().is_some();
        rt.telemetry.track_client(&input.into_value())?;
        Ok(if has_request { json!({}) } else { Value::Null })
    });
}

fn chatgpt(commands: &mut Commands) {
    commands.on("chatgpt.status", |rt, input| async move {
        let state = rt.app.chatgpt.state(input.flag("refresh")?).await;
        Ok(json!({ "chatgpt": state }))
    });
    commands.on("chatgpt.login", |rt, _| async move {
        Ok(json!({ "chatgpt": rt.app.chatgpt.login()? }))
    });
    commands.on("chatgpt.login.cancel", |rt, _| async move {
        Ok(json!({ "chatgpt": rt.app.chatgpt.cancel_login() }))
    });
    commands.on("chatgpt.priority", |rt, input| async move {
        let id = input.required("id")?;
        let priority: Option<ChatGptPriority> = field(&input, "priority")?;
        let priority = priority.ok_or_else(|| Error::invalid("priority is required"))?;
        Ok(json!({ "chatgpt": rt.app.chatgpt.prioritize(id, priority).await? }))
    });
    commands.on("chatgpt.remove", |rt, input| async move {
        let id = input.required("id")?;
        Ok(json!({ "chatgpt": rt.app.chatgpt.remove(id).await? }))
    });
}

/// Only these fields of a command, for a type that refuses others.
fn only(input: &CommandInput, keys: &[&str]) -> Value {
    let pick = |key: &&str| Some(((*key).to_owned(), input.get(key)?.clone()));
    Value::Object(keys.iter().filter_map(pick).collect::<JsonObject>())
}

fn dictionary(commands: &mut Commands) {
    commands.on("dictionary.list", |rt, _| async move {
        Ok(json!({ "dictionary": rt.app.state.dictionary.snapshot().await? }))
    });
    commands.on("dictionary.sync", |rt, _| async move {
        Ok(json!({ "dictionary": rt.app.state.dictionary.sync().await? }))
    });
    commands.on("dictionary.save", |rt, input| async move {
        let write = DictionaryWrite::parse(only(&input, &["entry", "expectedRevision"]))?;
        Ok(json!({ "dictionary": rt.app.state.dictionary.save(write).await? }))
    });
    commands.on("dictionary.forget", |rt, input| async move {
        let entry = DictionaryDelete::parse(only(&input, &["id", "expectedRevision"]))?;
        Ok(json!({ "dictionary": rt.app.state.dictionary.forget(entry).await? }))
    });
}

fn twin(commands: &mut Commands) {
    commands.on("twin.get", |rt, _| async move {
        Ok(json!({ "twin": rt.app.twin.get().await? }))
    });
    commands.on("twin.scan", |rt, _| async move {
        Ok(json!({ "twin": rt.app.twin.scan().await? }))
    });
    commands.on("twin.cancel", |rt, _| async move {
        Ok(json!({ "twin": rt.app.twin.cancel().await? }))
    });
    commands.on("twin.train", |rt, input| async move {
        Ok(json!({ "twin": rt.app.twin.train(input.into_value()).await? }))
    });
    commands.on("twin.configure", |rt, input| async move {
        Ok(json!({ "twin": rt.app.twin.configure(input.into_value()).await? }))
    });
    commands.on("twin.update", |rt, input| async move {
        Ok(json!({ "twin": rt.app.twin.update(input.into_value()).await? }))
    });
    commands.on("twin.review", |rt, input| async move {
        Ok(json!({ "twin": rt.app.twin.review(input.into_value()).await? }))
    });
    commands.on("twin.forget", |rt, input| async move {
        Ok(json!({ "twin": rt.app.twin.forget(input.into_value()).await? }))
    });
    commands.on("twin.teach", |rt, input| async move {
        Ok(json!({ "twin": rt.app.twin.teach(input.into_value()).await? }))
    });
}
