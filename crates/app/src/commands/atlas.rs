//! The pages, boards and records of the project and of the person.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fl_atlas::{AtlasCode, CardInput, Space, atlas_error, card_path, valid_path};
use fl_base::json::JsonObject;
use fl_base::{Abort, Error, Result, time};
use fl_events::memory::MemoryStatus;
use fl_ports::{CommandInput, LinesHome, MemoryPort as _};
use fl_proto_services::atlas::{AtlasBoardMeta, AtlasCard, LocalAtlasSpace};
use serde_json::{Value, json};

use super::unfinished::unfinished;
use super::{Commands, Runtime, field};
use crate::ports::server_link::ServerLink;

const TIMEOUT: Duration = Duration::from_secs(60);

/// What every handler of this table gets.
struct Call {
    rt: Arc<Runtime>,
    input: CommandInput,
    signal: Abort,
}

impl Call {
    fn space(&self) -> Result<Arc<Space>> {
        let space: Option<LocalAtlasSpace> = field(&self.input, "space")?;
        let space = space.ok_or_else(|| Error::invalid("space is required"))?;
        self.rt.app.atlas.space(Some(space))
    }

    fn path(&self) -> Result<&str> {
        valid_path(self.input.required("path")?)
    }

    fn required(&self, key: &str) -> Result<&str> {
        self.input.required(key)
    }

    fn value(&self, key: &str) -> Value {
        self.input.get(key).cloned().unwrap_or_default()
    }
}

/// Adds a handler. The third space, "Server", is the personal space of the linked server: commands
/// about it travel the link.
fn on<F, A>(commands: &mut Commands, name: &'static str, answer: F)
where
    F: Fn(Call) -> A + Clone + Send + Sync + 'static,
    A: Future<Output = Result<Value>> + Send + 'static,
{
    commands.on(name, move |rt, input| {
        let answer = answer.clone();
        async move {
            if input.get("space").and_then(Value::as_str) == Some("server") {
                let mut command: JsonObject = fl_base::json::from_value(input.into_value())?;
                command.insert("space".into(), "personal".into());
                let reply = LinesHome::at_server(&ServerLink::of_process(), command).await?;
                return Ok(Value::Object(reply));
            }
            let signal = Abort::timeout(TIMEOUT);
            answer(Call { rt, input, signal }).await
        }
    });
}

pub(super) fn add(commands: &mut Commands) {
    pages(commands);
    boards(commands);
    proposals(commands);
    memory(commands);
    on(commands, "atlas.search", |call| async move {
        let limit = call.input.count("limit")?;
        let limit = limit.map(|limit| usize::try_from(limit).unwrap_or(usize::MAX));
        let space = field(&call.input, "space")?;
        let query = call.required("query")?;
        let atlas = &call.rt.app.atlas;
        let hits = atlas.search(query, space, limit, &call.signal).await?;
        Ok(json!({ "hits": hits }))
    });
    on(commands, "atlas.unfinished", |call| async move {
        Ok(json!({ "items": unfinished(&call.rt.app, &call.signal).await? }))
    });
    on(commands, "atlas.import.kanban", |call| async move {
        let state = call.value("state");
        let boards = call.rt.app.atlas.import_kanban(state, &call.signal).await?;
        Ok(json!({ "boards": boards }))
    });
}

fn pages(commands: &mut Commands) {
    on(commands, "atlas.tree", |call| async move {
        let catalog = call.space()?.catalog(&call.signal).await?;
        Ok(serde_json::to_value(catalog.tree())?)
    });
    on(commands, "atlas.read", |call| async move {
        let document = call.space()?.read(call.path()?, &call.signal).await?;
        Ok(serde_json::to_value(document)?)
    });
    on(commands, "atlas.write", |call| async move {
        let text = call.input.get("text").and_then(Value::as_str);
        let text = text.ok_or_else(|| Error::invalid("text is required"))?;
        let expected = match call.input.get("expectedRevision") {
            Some(Value::Null) => None,
            Some(Value::String(revision)) => Some(revision.as_str()),
            _ => return Err(Error::invalid("expectedRevision is required")),
        };
        let space = call.space()?;
        let revision = space
            .write(call.path()?, text, expected, &call.signal)
            .await?;
        Ok(json!({ "revision": revision }))
    });
    on(commands, "atlas.move", |call| async move {
        let (from, to) = (call.required("from")?, call.required("to")?);
        call.space()?.move_to(from, to, &call.signal).await?;
        Ok(json!({}))
    });
    on(commands, "atlas.delete", |call| async move {
        let id = call.space()?.trash(call.path()?, &call.signal).await?;
        Ok(json!({ "id": id }))
    });
    on(commands, "atlas.trash.list", |call| async move {
        Ok(json!({ "items": call.space()?.trash_list(&call.signal).await? }))
    });
    on(commands, "atlas.trash.restore", |call| async move {
        let id = call.required("id")?;
        let path = call.space()?.restore(id, &call.signal).await?;
        Ok(json!({ "path": path }))
    });
    on(commands, "atlas.image.add", |call| async move {
        let bytes = STANDARD
            .decode(call.required("data")?)
            .map_err(|error| Error::invalid(error.to_string()))?;
        let name = call.required("name")?;
        let space = call.space()?;
        let added = space.add_image(call.path()?, name, bytes, &call.signal);
        let added = added.await?;
        Ok(json!({ "name": added }))
    });
    on(commands, "atlas.link", |call| async move {
        let session = call.required("sessionId")?;
        let space = call.space()?;
        space.link(call.path()?, session, &call.signal).await?;
        Ok(json!({}))
    });
}

fn boards(commands: &mut Commands) {
    on(commands, "atlas.board.get", |call| async move {
        let board = call.space()?.board(call.path()?, &call.signal).await?;
        Ok(serde_json::to_value(board)?)
    });
    on(commands, "atlas.board.save", |call| async move {
        let board = AtlasBoardMeta::parse(call.value("board"))?;
        let space = call.space()?;
        let revision = space.save_board(call.path()?, board, &call.signal).await?;
        Ok(json!({ "revision": revision }))
    });
    on(commands, "atlas.card.save", |call| async move {
        let card = CardInput::Whole(Box::new(AtlasCard::parse(call.value("card"))?));
        let board = call.required("board")?;
        let saved = call.space()?.card(board, card, None, &call.signal).await?;
        Ok(json!({ "revision": saved.revision }))
    });
    on(commands, "atlas.card.delete", |call| async move {
        let path = card_path(call.required("board")?, call.required("id")?)?;
        let id = call.space()?.trash(&path, &call.signal).await?;
        Ok(json!({ "id": id }))
    });
}

fn proposals(commands: &mut Commands) {
    on(commands, "atlas.proposals.list", |call| async move {
        let space = field(&call.input, "space")?;
        let path = match call.input.get("path") {
            Some(_) => Some(call.path()?),
            None => None,
        };
        let proposals = call.rt.app.atlas.proposals();
        let list = proposals.list(space, path, &call.signal).await?;
        Ok(json!({ "proposals": list }))
    });
    on(commands, "atlas.proposals.accept", |call| async move {
        let text: Option<String> = field(&call.input, "text")?;
        let id = call.required("id")?;
        let atlas = &call.rt.app.atlas;
        let revision = atlas.accept(id, text.as_deref(), &call.signal).await?;
        Ok(json!({ "revision": revision }))
    });
    on(commands, "atlas.proposals.reject", |call| async move {
        let id = call.required("id")?;
        call.rt.app.atlas.reject(id, &call.signal).await?;
        Ok(json!({}))
    });
}

fn memory(commands: &mut Commands) {
    on(commands, "memory.list", |call| async move {
        let now = time::now_ms();
        let is_valid = |until: &String| time::parse_iso(until).is_some_and(|until| until > now);
        let records = call.rt.app.state.memory.list().await?;
        let records: Vec<Value> = records
            .into_iter()
            .filter(|record| record.status == MemoryStatus::Active)
            .filter(|record| record.expires_at.as_ref().is_none_or(is_valid))
            .map(|record| {
                let topic = record.topics.and_then(|topics| topics.into_iter().next());
                json!({
                    "id": record.id,
                    "topic": topic.unwrap_or_default(),
                    "text": record.content,
                    "kind": record.kind,
                    "sources": record.sources,
                    "created": record.created_at,
                })
            })
            .collect();
        Ok(json!({ "records": records }))
    });
    on(commands, "memory.forget", |call| async move {
        let id = call.required("id")?;
        let memory = &call.rt.app.state.memory;
        let records = memory.list().await?;
        let record = records.iter().find(|record| record.id == id);
        let record = record.ok_or_else(|| atlas_error(AtlasCode::NotFound, None))?;
        memory.forget(id, record.revision).await?;
        Ok(json!({}))
    });
}
