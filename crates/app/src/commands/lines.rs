//! What the window of Lines asks for.

use std::future::Future;
use std::sync::{Arc, PoisonError};

use fl_atlas::lines::{LedgerKey, Send, resolve_skill};
use fl_base::{Error, Result, time, utf16};
use fl_events::command::RunCommand;
use fl_lines::{Line, undo};
use fl_ports::{CommandInput, GitHubChannel as _};
use fl_proto_services::lines::{LinesFeedback, LinesSnoozeUntil, LinesThreadStatus};
use fl_proto_services::lines_activity::LinesActionBatch;
use serde_json::{Value, json};

use super::{Commands, field, read};
use crate::service::Home;

const CONTEXT_MAX: usize = 20_000;

/// What every handler of this table gets.
struct Call {
    home: Home,
    input: CommandInput,
}

impl Call {
    fn required(&self, key: &str) -> Result<&str> {
        self.input.required(key)
    }

    fn value(&self, key: &str) -> Value {
        self.input.get(key).cloned().unwrap_or_default()
    }

    fn line(&self) -> Result<Arc<Line>> {
        let id = self.input.get("lineId").and_then(Value::as_str);
        self.home.runtime.find(id.unwrap_or_default())
    }

    fn typed<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<T> {
        field(&self.input, key)?.ok_or_else(|| Error::invalid(format!("{key} is required")))
    }
}

fn on<F, A>(commands: &mut Commands, name: &'static str, answer: F)
where
    F: Fn(Call) -> A + Clone + std::marker::Send + Sync + 'static,
    A: Future<Output = Result<Value>> + std::marker::Send + 'static,
{
    commands.on(name, move |rt, input| {
        let answer = answer.clone();
        async move {
            let home = rt.app.lines.clone();
            let home =
                home.ok_or_else(|| Error::invalid("Open the Lines workspace for this command."))?;
            answer(Call { home, input }).await
        }
    });
}

pub(super) fn add(commands: &mut Commands) {
    state(commands);
    github(commands);
    messages(commands);
    lines(commands);
    threads(commands);
    watches(commands);
}

fn state(commands: &mut Commands) {
    on(commands, "lines.state", |call| async move {
        call.home.runtime.state()
    });
    on(commands, "lines.actions", |call| async move {
        let batch = LinesActionBatch::parse(call.input.into_value())?;
        call.home.runtime.observe(batch).await?;
        Ok(json!({}))
    });
    on(commands, "lines.settings.change", |call| async move {
        call.home.runtime.change(call.value("patch")).await?;
        Ok(json!({}))
    });
    on(commands, "lines.event", |call| async move {
        call.home.runtime.relay(call.input.into_value()).await?;
        Ok(Value::Null)
    });
    for (name, paused) in [("lines.pause", true), ("lines.resume", false)] {
        on(commands, name, move |call| async move {
            let id = call.input.get("lineId").or_else(|| call.input.get("id"));
            let results = call.home.runtime.pause(id.and_then(Value::as_str), paused);
            Ok(json!({ "results": results.await? }))
        });
    }
    for (name, approve) in [
        ("lines.skill.approve", true),
        ("lines.skill.discard", false),
    ] {
        on(commands, name, move |call| async move {
            let line = call.line()?;
            resolve_skill(&line.book, call.required("name")?, approve).await?;
            Ok(json!({}))
        });
    }
}

fn github(commands: &mut Commands) {
    on(commands, "lines.github.state", |call| async move {
        Ok(json!({ "github": call.home.github.state().await? }))
    });
    on(commands, "lines.github.comment", |call| async move {
        let id = call.required("id")?.parse();
        let id: i64 = id.map_err(|_| Error::invalid("id is invalid"))?;
        let (line, repo) = (call.required("lineId")?, call.required("repo")?);
        let comment = call.home.github.comment_of(line, repo, id).await?;
        Ok(json!({ "comment": comment }))
    });
    on(commands, "lines.github.connect", |call| async move {
        Ok(json!({ "url": call.home.github.connect().await? }))
    });
    on(commands, "lines.github.disconnect", |call| async move {
        Ok(json!({ "url": call.home.github.disconnect().await? }))
    });
    on(commands, "lines.github.login", |call| async move {
        call.home.github.login(call.required("login")?).await?;
        Ok(json!({}))
    });
    on(commands, "lines.github.pulls", |call| async move {
        let (line, repo) = (call.required("lineId")?, call.required("repo")?);
        Ok(json!({ "pulls": call.home.github.pulls(line, repo).await? }))
    });
}

fn messages(commands: &mut Commands) {
    on(commands, "lines.inbox.respond", |call| async move {
        let id = call.required("itemId")?.to_owned();
        let response = call.value("response");
        call.home.runtime.respond(id, response).await?;
        Ok(json!({}))
    });
    on(commands, "lines.read", |call| async move {
        let line = call.line()?;
        let (left, known): (u64, u64) = (call.typed("unread")?, call.typed("known")?);
        let saving = {
            let mut book = line.book.lock().unwrap_or_else(PoisonError::into_inner);
            // Messages that arrived after the person looked stay unread.
            let unread = left + book.channels.unread.saturating_sub(known);
            (unread < book.channels.unread).then(|| {
                book.channels.unread = unread;
                book.save(&[LedgerKey::Channels])
            })
        };
        if let Some(saving) = saving {
            saving.await?;
        }
        Ok(json!({}))
    });
    on(commands, "lines.send", |call| async move {
        let line = call.line()?;
        let send = Send::parse(call.input.into_value())?;
        let attached: usize = send.context.iter().map(|item| utf16::len(&item.text)).sum();
        if attached > CONTEXT_MAX {
            return Err(Error::invalid("Too much attached. Select less."));
        }
        let run = RunCommand {
            prompt: send.text,
            attachments: Some(send.attachments),
            inline_images: Some(send.inline_images),
            ..RunCommand::default()
        };
        let said = line.person(run, send.origin, Some(send.context));
        call.home.runtime.background(said);
        Ok(json!({}))
    });
    on(commands, "lines.undo", |call| async move {
        undo(call.line()?, call.required("entryId")?.to_owned()).await?;
        Ok(json!({}))
    });
    on(commands, "lines.snooze", |call| async move {
        let line = call.line()?;
        let id = call.required("toolCallId")?.to_owned();
        let until = LinesSnoozeUntil::parse(call.value("until"))
            .map_err(|_| Error::invalid("until needs at, back or desk"))?;
        line.snooze(id, until).await?;
        Ok(json!({}))
    });
    on(commands, "lines.feedback", |call| async move {
        let line = call.line()?;
        let value: LinesFeedback = call.typed("value")?;
        let reason: Option<String> = field(&call.input, "reason")?;
        let id = call.required("toolCallId")?;
        line.memory.feedback(id, value, reason.as_deref()).await?;
        Ok(json!({}))
    });
}

fn lines(commands: &mut Commands) {
    on(commands, "lines.line.create", |call| async move {
        let mut fields = call.input.forwarded();
        fields.shift_remove("type");
        let line = call.home.runtime.create(Value::Object(fields)).await?;
        Ok(json!({ "line": line }))
    });
    on(commands, "lines.line.update", |call| async move {
        let patch = call.value("patch");
        call.home
            .runtime
            .update(call.required("id")?, patch)
            .await?;
        Ok(json!({}))
    });
    on(commands, "lines.line.reorder", |call| async move {
        let ids: Vec<String> = read(call.value("ids"))?;
        call.home.runtime.reorder(ids).await?;
        Ok(json!({}))
    });
    on(commands, "lines.line.delete", |call| async move {
        call.home.runtime.remove(call.required("id")?).await?;
        Ok(json!({}))
    });
}

fn threads(commands: &mut Commands) {
    on(commands, "lines.threads.save", |call| async move {
        let line = call.line()?;
        let (thread, saving) = {
            let mut book = line.book.lock().unwrap_or_else(PoisonError::into_inner);
            book.upsert(call.value("thread"), true, false)?
        };
        saving.await?;
        Ok(json!({ "thread": thread }))
    });
    on(commands, "lines.threads.close", |call| async move {
        let line = call.line()?;
        let status: LinesThreadStatus = call.typed("status")?;
        if !matches!(
            status,
            LinesThreadStatus::Done | LinesThreadStatus::Cancelled
        ) {
            return Err(Error::invalid("status must be done or cancelled"));
        }
        let (id, reason) = (call.required("id")?, call.required("reason")?);
        let saving = {
            let mut book = line.book.lock().unwrap_or_else(PoisonError::into_inner);
            book.close(id, status, reason)?
        };
        saving.await?;
        Ok(json!({}))
    });
}

fn watches(commands: &mut Commands) {
    on(commands, "lines.watches.save", |call| async move {
        let id = call.line()?.save_watch(call.value("watch")).await?;
        Ok(json!({ "id": id }))
    });
    on(commands, "lines.watches.delete", |call| async move {
        call.line()?.remove_watch(call.required("id")?).await?;
        Ok(json!({}))
    });
    on(commands, "lines.watches.run", |call| async move {
        let line = call.line()?;
        let watch = line.watch(call.required("id")?)?;
        let run = line.start_watch(watch, time::now_ms(), None);
        call.home.runtime.background(run);
        Ok(json!({}))
    });
}
