//! What the person does in the pane. Importing logins is theirs alone: no tool reaches it.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result, json as read};
use fl_browser_vault::{
    Host, ImportRequest, host_of, import_logins, import_password_file, is_under, login_sites,
    login_sources,
};
use fl_proto::Validate;
use fl_proto_services::browser::{LoginImportResult, LoginKind, MAIN_PROFILE};
use fl_proto_services::browser_command::{BrowserCommand, PageCommand};
use serde_json::{Value, json};

use crate::open::OpenRequest;
use crate::reply::{Control, OpenedBy, Status};
use crate::service::BrowserService;

const READ: Duration = Duration::from_secs(3 * 60);
/// Opening may first download a browser.
const OPEN: Duration = Duration::from_secs(30 * 60);
/// A page may load slowly, and the helper has its own limits below this one.
const PAGE: Duration = Duration::from_secs(90);

/// The commands that act on the page of an open browser.
const PAGE_ACTIONS: [&str; 13] = [
    "watch",
    "unwatch",
    "navigate",
    "tab",
    "input",
    "files",
    "control",
    "decline",
    "pause",
    "resume",
    "passkey",
    "saveLogin",
    "logs",
];

/// Answers a `browser` command of the window.
pub fn browser_command(
    service: &Arc<BrowserService>,
    command: Value,
) -> BoxFuture<'static, Result<Value>> {
    let service = Arc::clone(service);
    Box::pin(async move {
        let action = command.get("action").and_then(Value::as_str);
        if action.is_some_and(|action| PAGE_ACTIONS.contains(&action)) {
            page(&service, command).await
        } else {
            window(&service, BrowserCommand::parse(command)?).await
        }
    })
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ForSession {
    session_id: String,
}

async fn page(service: &Arc<BrowserService>, command: Value) -> Result<Value> {
    let ForSession { session_id } = read::from_value(command.clone())?;
    fl_proto::check::len(&session_id, 1, 200, "", "sessionId")?;
    let mut command: PageCommand = read::read(command)?;
    command.validate("")?;
    // What an answer holds when there is no browser.
    let none = match command {
        PageCommand::Control { .. } | PageCommand::Pause | PageCommand::Resume { .. } => {
            json!({ "state": null })
        }
        PageCommand::Logs { .. } => json!({ "logs": [] }),
        _ => json!({}),
    };
    let command =
        serde_json::to_value(command).map_err(|error| Error::invalid(error.to_string()))?;
    let limit = Abort::timeout(PAGE);
    let reply = service.pane(&session_id, command, &limit).await?;
    let empty = reply.as_object().is_some_and(serde_json::Map::is_empty);
    Ok(if empty { none } else { reply })
}

/// While the agent drives, the window only watches.
fn undriven(service: &BrowserService, session_id: &str) -> Result<()> {
    let view = service.view(session_id);
    if view.is_some_and(|view| view.status == Status::Open && view.control == Control::Agent) {
        return Err(Error::invalid(
            "The agent has control of this browser. Take control first.",
        ));
    }
    Ok(())
}

fn announce(service: &BrowserService, sessions: &[String], imported: &LoginImportResult) {
    let text = format!(
        "Logins were imported: {} sites are signed in now.",
        imported.sites
    );
    for session in sessions {
        service.notice(session, &text);
    }
}

async fn import(service: &Arc<BrowserService>, request: ImportRequest) -> Result<Value> {
    let vault = &service.vault;
    let sites = request.sites.clone();
    let cookies = request.kinds.contains(&LoginKind::Cookies);
    let profile = request.profile.clone();
    let limit = Abort::timeout(READ);
    let imported = import_logins(vault.clone(), request, limit, Host::current()).await?;
    vault.mark_offered().await?;
    let mut signed_in = service.sessions();
    if cookies {
        let profile = profile.unwrap_or_else(|| MAIN_PROFILE.to_owned());
        signed_in = service.using(&profile);
        let mut cookies = vault.storage_state(Some(profile.clone())).await?.cookies;
        cookies.retain(|cookie| {
            let host = host_of(&cookie.domain);
            sites.iter().any(|site| is_under(&host, site))
        });
        service.sign_in(&profile, cookies).await?;
    }
    announce(service, &signed_in, &imported);
    Ok(json!({ "imported": imported }))
}

async fn window(service: &Arc<BrowserService>, command: BrowserCommand) -> Result<Value> {
    let vault = &service.vault;
    Ok(match command {
        BrowserCommand::State { session_id } => json!({
            "state": service.state(&session_id).as_deref(),
            "offerImport": !vault.offered().await?,
        }),
        BrowserCommand::Open {
            session_id,
            mode,
            url,
            profile,
            extensions,
        } => {
            undriven(service, &session_id)?;
            let request = OpenRequest {
                mode,
                url,
                opened_by: OpenedBy::Person,
                extensions: extensions.unwrap_or(true),
                profile,
            };
            let limit = Abort::timeout(OPEN);
            let opened = service.open(&session_id, request, &limit).await?;
            if let Some(error) = opened.error {
                return Err(Error::invalid(error));
            }
            json!({ "state": service.state(&session_id).as_deref() })
        }
        BrowserCommand::Close { session_id } => {
            undriven(service, &session_id)?;
            service.close(&session_id).await;
            json!({ "state": null })
        }
        BrowserCommand::Sources {} => json!({ "sources": login_sources(Host::current()).await? }),
        BrowserCommand::Sites { source } => {
            let limit = Abort::timeout(READ);
            json!({ "sites": login_sites(source, limit, Host::current()).await? })
        }
        BrowserCommand::Import {
            source,
            sites,
            kinds,
            profile,
        } => {
            let request = ImportRequest {
                source,
                sites,
                kinds,
                profile,
            };
            import(service, request).await?
        }
        BrowserCommand::ImportFile { text } => {
            let imported = import_password_file(vault.clone(), &text).await?;
            vault.mark_offered().await?;
            announce(service, &service.sessions(), &imported);
            json!({ "imported": imported })
        }
        BrowserCommand::List {} => json!({ "sites": vault.sites().await? }),
        BrowserCommand::Remove { sites } => {
            vault.remove(sites.clone()).await?;
            service.forget(&sites).await?;
            json!({ "sites": vault.sites().await? })
        }
        BrowserCommand::Offered {} => {
            vault.mark_offered().await?;
            json!({})
        }
    })
}
