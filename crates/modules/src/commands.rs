//! The `modules.*` commands of the window.

use std::sync::Arc;

use fl_base::{BoxFuture, Error, Result, json, utf16};
use fl_events::command::{Command, RoutedCommand};
use fl_events::module_surface::ModuleSurfaceInput;
use fl_ports::{CommandInput, CommandTable, Handler, Reply, SessionPool, reply};
use fl_proto::check::len;
use fl_proto::module_marketplace::MarketplaceAction;
use fl_proto::modules::{ModuleChange, ModuleFrameRequest, module_id};
use serde_json::{Value, json};

use crate::interface::SurfaceTarget;
use crate::service::ModuleService;

/// The commands of this crate.
pub const MODULE_COMMANDS: [&str; 7] = [
    "modules.list",
    "modules.marketplace",
    "modules.change",
    "modules.surface",
    "modules.invoke",
    "modules.styles",
    "modules.authorize",
];

/// UTF-16 units of a request from a page.
const MAX_REQUEST: usize = 64_000;

/// The handlers of `MODULE_COMMANDS`. A page that calls a tool goes through the session it is in.
pub fn module_commands(service: ModuleService, sessions: Arc<dyn SessionPool>) -> CommandTable {
    let run = move |input: CommandInput| -> BoxFuture<'static, Result<Reply>> {
        Box::pin(run(service.clone(), Arc::clone(&sessions), input))
    };
    let handler: Arc<dyn Handler> = Arc::new(run);
    let mut table = CommandTable::new();
    for name in MODULE_COMMANDS {
        table.on(name, Arc::clone(&handler));
    }
    table
}

/// The page that a command is about.
fn target(input: &CommandInput) -> Result<SurfaceTarget<'_>> {
    let text = |key| input.get(key).and_then(Value::as_str).unwrap_or_default();
    let (module, surface, revision) = (text("name"), text("surface"), text("revision"));
    module_id(module, "", "name")?;
    module_id(surface, "", "surface")?;
    len(revision, 1, 128, "", "revision")?;
    let session_id = input.optional_id("sessionId")?;
    Ok(SurfaceTarget {
        session_id,
        module,
        surface,
        revision,
    })
}

fn request(input: &CommandInput) -> Result<ModuleFrameRequest> {
    Ok(ModuleFrameRequest::parse(
        input.get("request").cloned().unwrap_or_default(),
    )?)
}

async fn run(
    service: ModuleService,
    sessions: Arc<dyn SessionPool>,
    input: CommandInput,
) -> Result<Reply> {
    let runtime = service.runtime();
    match input.kind() {
        "modules.list" => {
            let state = runtime.state(input.optional_id("sessionId")?).await?;
            reply(json!({ "moduleState": state }))
        }
        "modules.marketplace" => {
            let action = MarketplaceAction::parse(input.to_value())?;
            let (market, state) = service.marketplace(action).await?;
            reply(json!({ "moduleMarketplace": market, "moduleState": state }))
        }
        "modules.change" => {
            let state = service
                .change(ModuleChange::parse(input.to_value())?)
                .await?;
            reply(json!({ "moduleState": state }))
        }
        "modules.surface" => {
            let html = runtime.surface_html(target(&input)?).await?;
            reply(json!({ "moduleHtml": html }))
        }
        "modules.styles" => {
            let (name, revision) = (input.required("name")?, input.required("revision")?);
            let styles = runtime.styles(name, revision).await?;
            reply(json!({ "moduleStyles": styles }))
        }
        "modules.authorize" => {
            runtime
                .authorize(target(&input)?, &request(&input)?)
                .await?;
            reply(json!({ "moduleAuthorized": true }))
        }
        "modules.invoke" => {
            let SurfaceTarget {
                module,
                surface,
                revision,
                ..
            } = target(&input)?;
            let frame = request(&input)?;
            let sent = json!({
                "name": module, "surface": surface, "revision": revision, "request": frame,
            });
            if utf16::len(&json::stringify(&sent)) > MAX_REQUEST {
                return Err(Error::invalid("Module request exceeds 64 KB"));
            }
            let command = Command::ModulesInvoke(Box::new(ModuleSurfaceInput {
                name: module.to_owned(),
                surface: surface.to_owned(),
                revision: revision.to_owned(),
                request: frame,
            }));
            let session_id = Some(input.required("sessionId")?.to_owned());
            let answer = sessions
                .send(RoutedCommand {
                    session_id,
                    command,
                })
                .await?;
            reply(json!({ "moduleResult": answer.into_json()? }))
        }
        kind => Err(Error::invalid(format!("unknown command: {kind}"))),
    }
}
