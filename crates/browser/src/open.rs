//! Opening the browser of a chat, and opening it again after an unlock.

use std::sync::Arc;
use std::time::Duration;

use fl_base::{Abort, BoxFuture, Error, Result, task};
use fl_proto_services::browser_extensions::BrowserMode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::BROWSER_FAILED;
use crate::chat::Chat;
use crate::profile::{Meant, Waiting, shown};
use crate::reply::{BrowserReply, OpenedBy};
use crate::service::{BrowserService, locked};

/// Opening a browser again after an unlock.
const MOVE: Duration = Duration::from_secs(2 * 60);

#[derive(Debug, Clone)]
pub struct OpenRequest {
    pub mode: BrowserMode,
    /// Absent stays at the address of the browser before it.
    pub url: Option<String>,
    pub opened_by: OpenedBy,
    /// With the person's extensions.
    pub extensions: bool,
    /// Profile id or name; absent keeps the chat's, or takes the project's last.
    pub profile: Option<String>,
}

#[derive(Deserialize)]
struct Started {
    notes: Vec<String>,
}

#[derive(Deserialize)]
struct Arrived {
    url: String,
    note: Option<String>,
    error: Option<String>,
    navigations: i64,
    notices: Vec<String>,
}

fn web(url: Option<String>) -> Option<String> {
    url.filter(|url| url.starts_with("http"))
}

impl BrowserService {
    /// True once per chat and mode: the guide of a mode is not repeated.
    pub fn first_open(&self, session_id: &str, mode: BrowserMode) -> bool {
        locked(&self.guided).insert((mode, session_id.to_owned()))
    }

    /// Starts the chat's browser, or switches its mode and carries the address over.
    pub fn open(
        self: &Arc<Self>,
        session_id: &str,
        request: OpenRequest,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<BrowserReply>> {
        let work = open(
            Arc::clone(self),
            session_id.to_owned(),
            request,
            signal.clone(),
        );
        let work = Box::pin(work);
        self.opening.run(session_id, "open a browser", work, signal)
    }

    async fn start(
        self: &Arc<Self>,
        session_id: &str,
        request: &OpenRequest,
        meant: &Meant,
        signal: &Abort,
        notes: &mut Vec<String>,
    ) -> Result<Arc<Chat>> {
        // Not at startup: reading the setting may open the system keychain.
        self.prune_history();
        let chat = Chat::new(
            session_id.to_owned(),
            request.mode,
            request.extensions,
            request.opened_by,
            meant.id.clone(),
        );
        self.chats.add(&chat);
        let peer = match self.host() {
            Ok(peer) => peer,
            Err(error) => {
                self.chats.drop_only(&chat);
                return Err(error);
            }
        };
        let _ = chat.peer.set(peer);
        self.close_when_idle(&chat);
        let params = json!({
            "sessionId": session_id,
            "mode": request.mode,
            "openedBy": request.opened_by,
            "extensions": request.extensions,
            "profile": { "id": meant.id, "name": meant.name },
        });
        let started = self.ask(&chat, "browser.open", params, signal).await;
        #[cfg(target_os = "macos")]
        self.helper.note_browsers().await;
        if chat.closed.is_aborted() {
            // Closed before the helper had heard of it, perhaps: then this is what closes it.
            self.shut(&chat).await;
            return Err(Error::new(BROWSER_FAILED, "The browser was closed."));
        }
        let started: Started = read(started?)?;
        notes.extend(started.notes);
        Ok(chat)
    }

    /// After an unlock: browsers that opened without the saved sessions get them.
    pub fn restore_logins(self: &Arc<Self>) -> BoxFuture<'static, Result<()>> {
        let work = self.chats.list().into_iter().map(|chat| {
            task::detached(
                "unlock a browser",
                Box::pin(unlocked(Arc::clone(self), chat)),
            )
        });
        let work: Vec<_> = work.collect();
        Box::pin(async move {
            let mut result = Ok(());
            for done in work {
                result = result.and(done.await);
            }
            result
        })
    }
}

pub(crate) fn read<T: serde::de::DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value)
        .map_err(|error| Error::new(BROWSER_FAILED, format!("The browser helper: {error}")))
}

async fn open(
    service: Arc<BrowserService>,
    session_id: String,
    request: OpenRequest,
    signal: Abort,
) -> Result<BrowserReply> {
    let current = service.chat(&session_id);
    // A browser that opened locked has no profile of its own yet.
    let own = current.as_ref().and_then(|chat| match chat.waiting() {
        Some(waiting) => waiting.wanted,
        None => Some(chat.profile.clone()),
    });
    let asked = request.profile.as_deref();
    let meant = service.profile(asked, own.as_deref()).await?;
    let wanted = asked.map(str::to_owned).or_else(|| own.clone());
    let name = shown(&meant.name);
    let mut notes = Vec::new();
    if current
        .as_ref()
        .is_some_and(|chat| chat.profile != meant.id)
    {
        notes.push(format!(
            "The browser was opened again with the sign-ins of the profile {name}; the other pages were closed."
        ));
    }
    if !meant.others.is_empty() {
        let others = meant.others.join(", ");
        notes.push(format!("Profile: {name}. Others: {others}."));
    }
    let mut url = request.url.clone();
    let kept = current.clone().filter(|chat| {
        let same = chat.mode == request.mode && chat.extensions == request.extensions;
        same && chat.profile == meant.id && chat.is_open()
    });
    let started = kept.is_none();
    let chat = match kept {
        Some(chat) => chat,
        None => {
            url = url.or_else(|| web(current.as_ref()?.url()));
            service.close(&session_id).await;
            let start = service.start(&session_id, &request, &meant, &signal, &mut notes);
            start.await?
        }
    };
    let params = json!({ "sessionId": session_id, "url": url });
    let arrived = service
        .ask(&chat, "browser.arrive", params, &signal)
        .await?;
    let arrived: Arrived = read(arrived)?;
    let before = chat.waiting().map_or(-1, |waiting| waiting.navigations);
    chat.set_waiting(meant.locked.then_some(Waiting {
        wanted,
        navigations: if started { arrived.navigations } else { before },
    }));
    notes.extend(arrived.note);
    notes.extend(arrived.notices);
    Ok(BrowserReply {
        ok: true,
        url: arrived.url,
        notes,
        error: arrived.error,
        ..BrowserReply::default()
    })
}

async fn unlocked(service: Arc<BrowserService>, chat: Arc<Chat>) -> Result<()> {
    let notice = |text: String| {
        let params = json!({ "sessionId": chat.session_id, "text": text });
        service.helper.notify("browser.notice", params);
    };
    if let Some(waiting) = chat.take_waiting() {
        match service.profile(waiting.wanted.as_deref(), None).await {
            Err(error) => notice(error.message),
            Ok(meant) if meant.id != chat.profile => {
                let name = shown(&meant.name);
                let paused = chat
                    .view()
                    .is_some_and(|view| view.busy || view.control == crate::reply::Control::Paused);
                if !paused && chat.navigations() == waiting.navigations {
                    return open_again(&service, &chat, &meant).await;
                }
                notice(format!(
                    "The saved logins are unlocked, but this browser was used since it opened, so it stays on the main profile. browser_open with profile \"{name}\" changes that."
                ));
            }
            Ok(_) => {}
        }
    }
    let saved = service.vault.storage_state(Some(chat.profile.clone()));
    service.add_cookies(&chat, saved.await?.cookies).await
}

async fn open_again(service: &Arc<BrowserService>, chat: &Arc<Chat>, meant: &Meant) -> Result<()> {
    let request = OpenRequest {
        mode: chat.mode,
        url: web(chat.url()),
        opened_by: chat.opened_by,
        extensions: chat.extensions,
        profile: Some(meant.id.clone()),
    };
    chat.discard();
    let limit = Abort::timeout(MOVE);
    service.open(&chat.session_id, request, &limit).await?;
    let name = shown(&meant.name);
    let text = format!(
        "The saved logins were unlocked: this browser was opened again with the sign-ins of the profile {name}."
    );
    let params = json!({ "sessionId": chat.session_id, "text": text });
    service.helper.notify("browser.notice", params);
    Ok(())
}
