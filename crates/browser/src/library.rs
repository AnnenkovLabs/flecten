//! Settings, section "Browser". The person's window only: no tool reaches it.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Result};
use fl_browser_extensions::{Choice, Installed};
use fl_browser_vault::{VisitQuery, generate_password};
use fl_proto_services::browser_library_command::LibraryCommand;
use serde_json::{Value, json};

use crate::service::BrowserService;

const FETCH: Duration = Duration::from_secs(3 * 60);

/// Answers a `browser.library` command of the window.
pub fn library_command(
    service: &Arc<BrowserService>,
    command: Value,
) -> BoxFuture<'static, Result<Value>> {
    let service = Arc::clone(service);
    Box::pin(async move {
        match LibraryCommand::parse(command)? {
            command @ (LibraryCommand::Extensions {}
            | LibraryCommand::Inspect { .. }
            | LibraryCommand::Install { .. }
            | LibraryCommand::Pair { .. }
            | LibraryCommand::Enable { .. }
            | LibraryCommand::Update { .. }
            | LibraryCommand::RemoveExtension { .. }) => extensions(&service, command).await,
            command => kept(&service, command).await,
        }
    })
}

fn installed(done: Installed) -> Value {
    let mut reply = json!({ "extension": done.extension });
    if let Some(failed) = done.failed.first() {
        reply["failedBuild"] = json!(failed);
    }
    reply
}

async fn extensions(service: &BrowserService, command: LibraryCommand) -> Result<Value> {
    let extensions = &service.extensions;
    let limit = Abort::timeout(FETCH);
    Ok(match command {
        LibraryCommand::Inspect { from } => {
            json!({ "offer": extensions.inspect(&from, &limit).await? })
        }
        LibraryCommand::Install { from, modes, other } => {
            let choice = Choice {
                modes: Some(modes),
                other,
            };
            installed(extensions.install(&from, &limit, choice).await?)
        }
        LibraryCommand::Pair { id, other } => {
            installed(extensions.pair(&id, &other, &limit).await?)
        }
        LibraryCommand::Enable { id, enabled } => {
            json!({ "extension": extensions.enable(&id, enabled).await? })
        }
        LibraryCommand::Update { id } => installed(extensions.update(&id, &limit).await?),
        LibraryCommand::RemoveExtension { id } => {
            extensions.remove(&id).await?;
            json!({ "extensions": extensions.list()? })
        }
        _ => json!({ "extensions": extensions.list()? }),
    })
}

async fn kept(service: &Arc<BrowserService>, command: LibraryCommand) -> Result<Value> {
    let (vault, history) = (&service.vault, &service.history);
    Ok(match command {
        LibraryCommand::Unlock { password } => {
            vault.unlock(password).await?;
            service.keep_waiting_sign_ins().await?;
            service.restore_logins().await?;
            json!({ "vault": vault.state()? })
        }
        LibraryCommand::Lock {} => {
            vault.lock();
            json!({ "vault": vault.state()? })
        }
        LibraryCommand::Password(change) => {
            vault.change_password(change).await?;
            json!({ "vault": vault.state()? })
        }
        LibraryCommand::Logins { find } => {
            json!({ "logins": vault.logins(find.unwrap_or_default()).await? })
        }
        LibraryCommand::SaveLogin { login } => json!({ "login": vault.save_login(login).await? }),
        LibraryCommand::DeleteLogins { ids } => {
            vault.delete_logins(ids).await?;
            json!({ "logins": vault.logins(String::new()).await? })
        }
        LibraryCommand::Reveal { id, what } => json!({ "secret": vault.reveal(id, what).await? }),
        LibraryCommand::Generate(options) => {
            json!({ "secret": { "value": generate_password(options) } })
        }
        LibraryCommand::Profiles {} => json!({ "profiles": vault.profiles().await? }),
        LibraryCommand::SaveProfile(draft) => {
            let saved = vault.save_profile(draft).await?;
            service.rename_profile(&saved.id, &saved.name);
            json!({ "profiles": vault.profiles().await? })
        }
        LibraryCommand::DeleteProfile { id } => {
            vault.delete_profile(id.clone()).await?;
            // Closed afterwards: what they hold has no profile to go back to.
            let using = service.using(&id);
            // Each one closes by itself, so waiting for one after another costs no more time.
            let closing: Vec<_> = using.iter().map(|session| service.close(session)).collect();
            for closed in closing {
                closed.await;
            }
            json!({ "profiles": vault.profiles().await? })
        }
        LibraryCommand::Contacts {} => json!({ "contacts": vault.contacts().await? }),
        LibraryCommand::SaveContact { contact } => {
            vault.save_contact(contact).await?;
            json!({ "contacts": vault.contacts().await? })
        }
        LibraryCommand::DeleteContact { id } => {
            vault.delete_contact(id).await?;
            json!({ "contacts": vault.contacts().await? })
        }
        LibraryCommand::Privacy {} => json!({ "privacy": vault.privacy().await? }),
        LibraryCommand::SavePrivacy { privacy } => {
            vault.save_privacy(privacy).await?;
            history.prune().await?;
            json!({ "privacy": privacy })
        }
        LibraryCommand::History {
            find,
            before,
            limit,
        } => {
            let query = VisitQuery {
                find,
                before,
                limit: Some(limit as usize),
                days: None,
            };
            json!({ "visits": history.list(query).await? })
        }
        LibraryCommand::DeleteVisits { ids } => {
            history.remove(ids).await?;
            json!({})
        }
        LibraryCommand::ClearHistory { since } => {
            history.clear(since).await?;
            json!({})
        }
        _ => json!({ "vault": vault.state()? }),
    })
}
