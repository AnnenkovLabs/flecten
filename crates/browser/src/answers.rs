//! What the helper asks the core and tells it.

use std::sync::Arc;

use fl_base::js::{Answer, Request, Service, number};
use fl_base::{BoxFuture, Error, Result, task};
use fl_browser_vault::{History, StorageState, VAULT_LOCKED};
use fl_proto_services::browser::VisitBy;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::logins::{Sent, params};
use crate::reply::BrowserEvent;
use crate::service::{BrowserService, locked};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Chrome,
    Camoufox,
}

#[derive(Deserialize)]
struct Engine {
    kind: Kind,
    extensions: bool,
}

/// The sign-ins of a browser, with what it had started with.
#[derive(Clone, Deserialize)]
pub(crate) struct SignIns {
    profile: String,
    seeded: StorageState,
    current: StorageState,
}

#[derive(Deserialize)]
struct Passkey {
    options: Value,
    origin: String,
    profile: Option<String>,
    login: Option<String>,
}

#[derive(Deserialize)]
struct Site {
    site: String,
}

#[derive(Deserialize)]
struct Told {
    state: Value,
    navigations: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Frame {
    session_id: String,
    page_id: u64,
    data: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Visited {
    session_id: String,
    url: String,
    title: String,
    by: VisitBy,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SentIn {
    session_id: String,
    #[serde(flatten)]
    login: Sent,
}

fn value(value: impl serde::Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|error| Error::internal(error.to_string()))
}

async fn answer(service: Arc<BrowserService>, request: Request) -> Result<Value> {
    let asked = request.params;
    let vault = &service.vault;
    match request.method.as_str() {
        "engine" => {
            let engine: Engine = params(asked)?;
            let (helper, id) = (Arc::clone(&service.helper), request.id);
            let progress = Arc::new(move |now: fl_browser_extensions::InstallProgress| {
                let (name, received, total) = (now.name, now.received, now.total);
                let now = json!({ "id": id, "name": name, "received": received, "total": total });
                helper.notify("engine.progress", now);
            });
            let path = match engine.kind {
                Kind::Chrome => service.programs.chrome(&request.signal, progress),
                Kind::Camoufox => service.programs.camoufox(&request.signal, progress),
            };
            Ok(service.parts(engine.kind, engine.extensions, &path.await?))
        }
        "signIns" => {
            let profile = asked.get("profile").and_then(Value::as_str);
            value(vault.storage_state(profile.map(str::to_owned)).await?)
        }
        "signIns.keep" => {
            let kept: SignIns = params(asked)?;
            service.keep_sign_ins(kept).await.map(|()| Value::Null)
        }
        "logins.known" => service.known_logins(&params::<Site>(asked)?.site).await,
        "logins" => service.offer_logins(params(asked)?).await,
        "logins.approve" => {
            let approved = service.approve_login(params(asked)?);
            approved.await.map(|()| Value::Null)
        }
        "logins.secret" => value(service.login_secret(params(asked)?).await?),
        "logins.newPassword" => value(service.new_password(&params(asked)?)?),
        "logins.save" => {
            let saved = service.save_login(params(asked)?);
            saved.await.map(|()| Value::Null)
        }
        "logins.offer" => service.offer_save(params(asked)?).await,
        "logins.neverOffer" => {
            let never = service.never_offer(&params::<Site>(asked)?.site);
            never.map(|()| Value::Null)
        }
        "passkeys.create" => {
            let wanted: Passkey = params(asked)?;
            let made = vault.create_passkey(wanted.options, wanted.origin, wanted.profile);
            made.await
        }
        "passkeys.sign" => {
            let wanted: Passkey = params(asked)?;
            let signed = vault.sign_passkey(wanted.options, wanted.origin, wanted.login);
            signed.await
        }
        method => Err(Error::invalid(format!("Unknown service {method}"))),
    }
}

impl BrowserService {
    /// A locked vault takes them once the person opens it.
    async fn keep_sign_ins(&self, kept: SignIns) -> Result<()> {
        let SignIns {
            profile,
            seeded,
            current,
        } = kept.clone();
        let done = self.vault.absorb(current, seeded, Some(profile)).await;
        match done {
            Err(error) if error.code == VAULT_LOCKED => {
                locked(&self.unkept).push(kept);
                Ok(())
            }
            done => done,
        }
    }

    pub(crate) async fn keep_waiting_sign_ins(&self) -> Result<()> {
        let waiting = std::mem::take(&mut *locked(&self.unkept));
        for kept in waiting {
            self.keep_sign_ins(kept).await?;
        }
        Ok(())
    }

    /// What a browser starts with.
    fn parts(&self, kind: Kind, extensions: bool, path: &std::path::Path) -> Value {
        let mut parts = json!({ "path": path, "addons": [], "extensions": [] });
        if !extensions {
            return parts;
        }
        let (name, found) = match kind {
            Kind::Chrome => ("extensions", self.extensions.chrome_loads().and_then(value)),
            Kind::Camoufox => ("addons", self.extensions.firefox_paths().and_then(value)),
        };
        match found {
            Ok(found) => parts[name] = found,
            // The browser says so, and runs without them.
            Err(error) => parts["problem"] = json!(error.message),
        }
        parts
    }

    fn visited(&self, visit: Visited) {
        let history: History = self.history.clone();
        let work = async move {
            let Visited {
                session_id,
                url,
                title,
                by,
            } = visit;
            // While the logins are locked nothing is recorded.
            let _ = history.add(&url, &title, &session_id, by).await;
        };
        task::spawn("browser history", Box::pin(work));
    }

    fn take(&self, method: &str, told: Value) -> Result<()> {
        match method {
            "alive" => {
                let call = number(&told, "id").and_then(|id| self.calls.get(id));
                if let Some(alive) = call.as_ref().and_then(|call| call.alive.as_ref()) {
                    alive();
                }
            }
            "browser.state" => {
                let Told { state, navigations } = params(told)?;
                let state = Arc::new(state);
                let session_id = state.get("sessionId").and_then(Value::as_str);
                if let Some(chat) = session_id.and_then(|id| self.chats.get(id)) {
                    chat.told(Arc::clone(&state), navigations);
                }
                (self.emit)(BrowserEvent::State { state });
            }
            "browser.frame" => {
                let Frame {
                    session_id,
                    page_id,
                    data,
                } = params(told)?;
                (self.emit)(BrowserEvent::Frame {
                    session_id,
                    page_id,
                    data,
                });
            }
            "browser.visited" => self.visited(params(told)?),
            "logins.sent" => {
                let sent: SentIn = params(told)?;
                self.login_sent(&sent.session_id, &sent.login);
            }
            "engine.closed" => self.extensions.firefox_closed(),
            _ => {}
        }
        Ok(())
    }
}

impl Service for BrowserService {
    fn answer(self: Arc<Self>, request: Request) -> BoxFuture<'static, Result<Answer>> {
        Box::pin(async move { answer(self, request).await.map(Answer::Value) })
    }

    fn notified(&self, method: &str, told: Value) {
        // A message this core cannot read has nobody to answer to.
        let _ = self.take(method, told);
    }

    fn stopped(&self, call: u64) -> Option<Error> {
        self.calls.get(call).and_then(|call| call.signal.reason())
    }
}
