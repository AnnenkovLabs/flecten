//! The saved chats: list, history, versions of messages, titles and copies.

use std::path::PathBuf;
use std::sync::Arc;

use fl_base::{Error, Result, task};
use fl_events::Event;
use fl_events::storage::{ForkSessionOptions, SessionListOptions};
use fl_lines::Projection;
use fl_move::assert_stays;
use fl_ports::{ChatNames as _, CommandInput, SessionLogs as _, TimedEvent};
use fl_proto::Validate as _;
use fl_proto::reasoning_effort::ReasoningEffort;
use fl_proto_services::moves::MoveMarkState;
use fl_session_host::{
    HistoryPages, MessageEdit, MessageEditOptions, MessageHistory, export_session,
};
use serde_json::{Value, json};

use super::{Commands, field, read};
use crate::service::AppService;

const GONE: [MoveMarkState; 2] = [MoveMarkState::Leaving, MoveMarkState::Left];

/// Fails for a chat that is on its way to another computer, or in one of the other `states`.
async fn stays(app: &AppService, id: &str, states: &'static [MoveMarkState]) -> Result<()> {
    let (cwd, id) = (app.cwd().to_owned(), id.to_owned());
    let check = move || assert_stays(&cwd, &id, states);
    task::blocking("moved chat", Box::new(check)).await
}

/// The effort a message is to be answered with.
pub(super) fn reasoning(input: &CommandInput) -> Result<Option<ReasoningEffort>> {
    field(input, "reasoning").map_err(|_| Error::invalid("reasoning is invalid"))
}

impl AppService {
    /// The history of a chat for a window. What a line thinks for itself stays out.
    async fn history(&self, id: &str) -> Result<MessageHistory> {
        let mut history = self.branches.read(id).await?;
        if let Some(home) = &self.lines {
            let projection = Projection::new(home.runtime.by_session(Some(id))?.as_ref());
            let shown = |entry: TimedEvent| -> Option<TimedEvent> {
                let event: Event = projection.apply(entry.event)?;
                Some(TimedEvent { event, ..entry })
            };
            history.events = history.events.into_iter().filter_map(shown).collect();
        }
        Ok(history)
    }

    /// The chats of the project with the lines that started them.
    pub(super) async fn list_chats(&self, options: SessionListOptions) -> Result<Value> {
        let sessions = self.saved.list(options).await?;
        let (origins, cwd): (_, PathBuf) = (self.origins.clone(), self.cwd().to_owned());
        let list = move || Ok(serde_json::to_value(origins.list(&cwd, sessions))?);
        task::blocking("line origins", Box::new(list)).await
    }
}

fn whole(history: &MessageHistory, acknowledge_only: bool) -> Result<Value> {
    if acknowledge_only {
        return Ok(json!({}));
    }
    Ok(serde_json::to_value(history)?)
}

/// Which chats a command asks for.
fn list_options(input: &CommandInput) -> Result<SessionListOptions> {
    let page = input.page()?;
    Ok(SessionListOptions {
        query: input
            .get("query")
            .and_then(Value::as_str)
            .map(str::to_owned),
        limit: page.limit,
        offset: page.offset,
    })
}

pub(super) fn add(commands: &mut Commands) {
    commands.on("sessions.list", |rt, input| async move {
        let sessions = rt.app.list_chats(list_options(&input)?).await?;
        Ok(json!({ "sessions": sessions }))
    });
    commands.on("sessions.search", |rt, input| async move {
        let options = list_options(&input)?;
        if options.query.is_none() {
            return Err(Error::invalid("query is required"));
        }
        Ok(json!({ "sessions": rt.app.saved.list(options).await? }))
    });
    let pages = Arc::new(HistoryPages::default());
    commands.on("sessions.get", move |rt, input| {
        let pages = pages.clone();
        async move {
            let id = input.required("id")?;
            if input.flag("versionsOnly")? {
                let history = rt.app.branches.read(id).await?;
                return Ok(json!({ "messageVersions": history.message_versions }));
            }
            let load = async { Ok(serde_json::to_value(rt.app.history(id).await?)?) };
            pages.page(&input, id, Box::pin(load)).await
        }
    });
    commands.on("sessions.edit", |rt, input| async move {
        if rt.app.lines.is_some() {
            return Err(Error::invalid("Send a new message to the line."));
        }
        let reasoning = reasoning(&input)?;
        let id = input.required("id")?.to_owned();
        stays(&rt.app, &id, &GONE).await?;
        let acknowledge_only = input.flag("acknowledgeOnly")?;
        let mut options: MessageEditOptions = read(input.to_value())?;
        options.validate("")?;
        let edit = MessageEdit {
            message_id: input.required("messageId")?.to_owned(),
            text: input.text("text")?.to_owned(),
            reasoning,
            options,
        };
        whole(&rt.app.branches.edit(id, edit).await?, acknowledge_only)
    });
    commands.on("sessions.branch", |rt, input| async move {
        let id = input.required("id")?.to_owned();
        stays(&rt.app, &id, &GONE).await?;
        let acknowledge_only = input.flag("acknowledgeOnly")?;
        let message = input.required("messageId")?.to_owned();
        let variant = input.required("variantId")?.to_owned();
        let history = rt.app.branches.select(id, message, variant).await?;
        whole(&history, acknowledge_only)
    });
    commands.on("sessions.export", |rt, input| async move {
        let path = export_session(rt.app.cwd(), input.required("id")?).await?;
        Ok(json!({ "exported": { "path": path } }))
    });
    commands.on("sessions.rename", |rt, input| async move {
        let (id, title) = (input.required("id")?, input.required("title")?);
        let session = rt.app.small_tasks.rename(id, title).await?;
        Ok(json!({ "session": session }))
    });
    commands.on("sessions.delete", |rt, input| async move {
        if rt.app.lines.is_some() {
            return Err(Error::invalid("Delete the line from Lines settings."));
        }
        let id = input.required("id")?;
        if input.get("confirm") != Some(&Value::Bool(true)) {
            return Err(Error::invalid("confirm: true is required"));
        }
        stays(&rt.app, id, &[MoveMarkState::Leaving]).await?;
        let deleted = rt.app.saved.delete(id, true).await?;
        if let Some(schedules) = &rt.schedules {
            schedules.forget(id).await?;
        }
        Ok(serde_json::to_value(deleted)?)
    });
    commands.on("sessions.fork", |rt, input| async move {
        if rt.app.lines.is_some() {
            return Err(Error::invalid("Create a new line in Lines settings."));
        }
        let id = input.required("id")?;
        let options = ForkSessionOptions {
            sequence: input.count("sequence")?,
            turn: input.count("turn")?,
            message: input.count("message")?,
            title: None,
        };
        if options.turn == Some(0) {
            return Err(Error::invalid("turn must be a positive integer"));
        }
        let session = rt.app.logs().fork(id, options).await?;
        Ok(json!({ "session": session }))
    });
}
