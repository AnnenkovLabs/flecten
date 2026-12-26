//! What clients can ask of the app. Every feature has a table; they are put together here.

mod atlas;
mod browser;
mod chats;
mod files;
mod git;
mod hook_test;
mod lines;
mod messages;
mod moves;
mod project_list;
mod project_state;
mod providers;
mod runs;
mod sandbox_move;
mod sandboxes;
mod server;
mod unfinished;
mod vr;

pub(crate) use vr::VrScenes;

use std::future::Future;
use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result, json};
use fl_observability::TelemetryRuntime;
use fl_orchestration::{ScheduleService, chat_commands, schedule_commands};
use fl_ports::{CommandInput, CommandTable, Peers, Reply, reply};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub use project_list::ProfileProjects;
pub(crate) use project_state::json_of;

use crate::service::AppService;

/// Whom a failed run belongs to.
#[derive(Debug, Clone, Default)]
pub(crate) struct RunContext {
    pub session_id: Option<String>,
    pub client_id: Option<String>,
}

/// Hears of runs that failed after their command was answered.
pub(crate) type RunFailed = Arc<dyn Fn(Error, RunContext) + Send + Sync>;

/// What the commands of a running app work with.
pub(crate) struct Runtime {
    pub app: Arc<AppService>,
    /// None in the home of Lines.
    pub schedules: Option<Arc<ScheduleService>>,
    /// None in the home of Lines, which has no chats side by side.
    pub peers: Option<Arc<dyn Peers>>,
    pub telemetry: Arc<TelemetryRuntime>,
    pub run_failed: RunFailed,
}

/// A table whose handlers share the runtime.
struct Commands {
    table: CommandTable,
    runtime: Arc<Runtime>,
}

impl Commands {
    /// Adds a handler. It answers with an object, or with null when there is nothing to say.
    fn on<F, A>(&mut self, name: &'static str, answer: F)
    where
        F: Fn(Arc<Runtime>, CommandInput) -> A + Send + Sync + 'static,
        A: Future<Output = Result<Value>> + Send + 'static,
    {
        let runtime = self.runtime.clone();
        let handler = move |input: CommandInput| -> BoxFuture<'static, Result<Reply>> {
            let answer = answer(runtime.clone(), input);
            Box::pin(async move {
                match answer.await? {
                    Value::Null => Ok(None),
                    answer => reply(answer),
                }
            })
        };
        self.table.on(name, Arc::new(handler));
    }
}

/// Reads what a client sent into a type.
fn read<T: DeserializeOwned>(value: Value) -> Result<T> {
    Ok(json::read(value)?)
}

/// A field of a command in a type; `None` when it is absent.
fn field<T: DeserializeOwned>(input: &CommandInput, key: &str) -> Result<Option<T>> {
    let value = input.get(key).cloned();
    Ok(value.map(|value| json::read_at(key, value)).transpose()?)
}

/// Every command of a running app. The storage has commands of its own, which work before it runs.
pub(crate) fn command_table(runtime: Arc<Runtime>) -> Result<CommandTable> {
    let app = runtime.app.clone();
    let mut commands = Commands {
        table: CommandTable::new(),
        runtime: runtime.clone(),
    };
    project_state::add(&mut commands);
    files::add(&mut commands);
    chats::add(&mut commands);
    providers::add(&mut commands);
    runs::add(&mut commands);
    messages::add(&mut commands);
    atlas::add(&mut commands);
    browser::add(&mut commands);
    git::add(&mut commands);
    lines::add(&mut commands);
    sandboxes::add(&mut commands);
    server::add(&mut commands);
    vr::add(&mut commands);
    let mut table = commands.table;
    for more in [
        fl_mcp_host::commands(app.servers()),
        fl_modules::module_commands((**app.modules()).clone(), app.pool.clone()),
        fl_review::commands(app.review.clone()),
        fl_review::voice_commands(app.voice.clone()),
        schedule_commands(runtime.schedules.clone()),
        fl_move::move_commands(Arc::new(moves::Workspace(app.clone()))),
        chat_commands(app.led.as_deref().cloned()),
    ] {
        table.merge(more)?;
    }
    Ok(table)
}
