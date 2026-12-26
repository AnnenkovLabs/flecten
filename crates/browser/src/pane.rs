//! What the window asks of open browsers.

use std::sync::Arc;

use fl_base::{Abort, BoxFuture, Result};
use fl_browser_vault::StoredCookie;
use serde_json::{Value, json};

use crate::chat::Chat;
use crate::helper::plain;
use crate::service::{BrowserService, CLOSE};

impl BrowserService {
    /// Chats with a browser.
    pub(crate) fn sessions(&self) -> Vec<String> {
        let chats = self.chats.list().into_iter();
        chats.map(|chat| chat.session_id.clone()).collect()
    }

    /// Chats with a browser in this profile.
    pub fn using(&self, profile: &str) -> Vec<String> {
        let chats = self.chats.list().into_iter();
        let using = chats.filter(|chat| chat.profile == profile);
        using.map(|chat| chat.session_id.clone()).collect()
    }

    /// Does what the person asks of the page in the pane; `command` is the `browser` command of
    /// the window. Without a browser there is nothing to do.
    pub fn pane(
        self: &Arc<Self>,
        session_id: &str,
        command: Value,
        signal: &Abort,
    ) -> BoxFuture<'static, Result<Value>> {
        let params = json!({ "sessionId": session_id, "command": command });
        let chat = self.chat(session_id);
        let (this, signal) = (Arc::clone(self), signal.clone());
        Box::pin(async move {
            let runs = |chat: &Arc<Chat>| {
                let peer = chat.peer.get();
                peer.is_some_and(|peer| !peer.ended.is_aborted())
            };
            let Some(chat) = chat.filter(runs) else {
                return Ok(json!({}));
            };
            let mut reply = this.ask(&chat, "browser.pane", params, &signal).await?;
            if let Some(marked) = reply.get_mut("marked") {
                *marked = this.privacy.hide(marked.take(), None).await?;
            }
            Ok(reply)
        })
    }

    /// Signs an open browser in with these too.
    pub(crate) async fn add_cookies(&self, chat: &Chat, cookies: Vec<StoredCookie>) -> Result<()> {
        let params = json!({ "sessionId": chat.session_id, "cookies": cookies });
        let limit = Abort::timeout(CLOSE);
        self.ask(chat, "browser.cookies", params, &limit)
            .await
            .map(drop)
    }

    /// Signs the open browsers of a profile in with what was imported.
    pub fn sign_in(
        self: &Arc<Self>,
        profile: &str,
        cookies: Vec<StoredCookie>,
    ) -> BoxFuture<'static, Result<()>> {
        let chats = self.chats.list().into_iter();
        let chats: Vec<_> = chats
            .filter(|chat| chat.profile == profile && chat.is_open())
            .collect();
        let this = Arc::clone(self);
        Box::pin(async move {
            for chat in chats {
                this.add_cookies(&chat, cookies.clone()).await?;
            }
            Ok(())
        })
    }

    /// The person removed these sites, so the open browsers forget them too.
    pub fn forget(&self, sites: &[String]) -> BoxFuture<'static, Result<()>> {
        let (running, params) = (self.helper.running(), json!({ "sites": sites }));
        Box::pin(async move {
            let Some(peer) = running else {
                return Ok(());
            };
            let limit = Abort::timeout(CLOSE);
            let answer = peer.request(peer.next_id(), "browser.forget", params, &limit);
            answer.await.map(drop).map_err(|error| plain(&peer, error))
        })
    }

    /// Leaves a line for the next result of the chat's browser.
    pub fn notice(&self, session_id: &str, text: &str) {
        let params = json!({ "sessionId": session_id, "text": text });
        self.helper.notify("browser.notice", params);
    }

    /// The open browsers of a profile show its new name.
    pub fn rename_profile(&self, id: &str, name: &str) {
        let params = json!({ "id": id, "name": name });
        self.helper.notify("browser.profile", params);
    }
}
