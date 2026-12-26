//! The end of browsers and of their helper: closed, unused, crashed, or with the runtime.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use fl_base::js::Peer;
use fl_base::{Abort, BoxFuture, task};
use serde_json::json;
use tokio::time::Instant;

use crate::chat::Chat;
use crate::reply::{BrowserEvent, BrowserReply};
use crate::service::{BrowserService, CLOSE, locked};

impl BrowserService {
    pub(crate) fn prune_history(&self) {
        if !self.pruned.swap(true, Ordering::Relaxed) {
            let prune = self.history.prune();
            let work = async move {
                let _ = prune.await;
            };
            task::spawn("old browser history", Box::pin(work));
        }
    }

    /// Its browsers are gone with it. The next `open` starts anew.
    pub(crate) fn helper_ended(&self, peer: &Arc<Peer>) {
        if self.helper.running().is_none() {
            self.extensions.firefox_closed();
            #[cfg(target_os = "macos")]
            task::spawn(
                "browsers without their helper",
                Box::pin(crate::left::end(self.helper.browsers.take())),
            );
        }
        for chat in self.chats.list() {
            let lost = chat.peer.get().is_some_and(|held| Arc::ptr_eq(held, peer));
            if let Some(state) = lost
                .then(|| chat.ended("failed", Some("The browser stopped.")))
                .flatten()
            {
                (self.emit)(BrowserEvent::State { state });
            }
        }
    }

    /// Closes the chat's browser as the agent asks, and says what came of it.
    pub fn close_reply(self: &Arc<Self>, session_id: &str) -> BoxFuture<'static, BrowserReply> {
        let closing = self.close(session_id);
        Box::pin(async move {
            let note = if closing.await {
                "The browser is closed."
            } else {
                "No browser was open."
            };
            BrowserReply {
                ok: true,
                url: "about:blank".into(),
                notes: vec![note.into()],
                ..BrowserReply::default()
            }
        })
    }

    /// Closes the chat's browser; says whether there was one.
    pub fn close(self: &Arc<Self>, session_id: &str) -> BoxFuture<'static, bool> {
        let Some(chat) = self.chats.take(session_id) else {
            return Box::pin(std::future::ready(false));
        };
        chat.closed.cancel();
        let this = Arc::clone(self);
        // It goes on to its end, or the sign-ins of the browser would be lost.
        let shut = task::detached(
            "close a browser",
            Box::pin(async move {
                this.shut(&chat).await;
                this.end_when_idle();
                Ok(())
            }),
        );
        Box::pin(async move {
            let _ = shut.await;
            true
        })
    }

    /// Ends the pages of a browser that is not among the open ones any more.
    pub(crate) async fn shut(&self, chat: &Chat) {
        let limit = Abort::timeout(CLOSE);
        let params = json!({ "sessionId": chat.session_id, "discard": chat.is_discarded() });
        let shut = self.ask(chat, "browser.close", params, &limit);
        let shut = tokio::time::timeout(CLOSE, shut).await;
        if !matches!(shut, Ok(Ok(_)))
            && let Some(state) = chat.ended("closed", None)
        {
            (self.emit)(BrowserEvent::State { state });
        }
    }

    /// Closes the browser after its time without use. A call that runs is use.
    pub(crate) fn close_when_idle(&self, chat: &Arc<Chat>) {
        let (this, limit) = (self.this.clone(), self.limits.chat);
        let (closed, chat) = (chat.closed.clone(), Arc::downgrade(chat));
        let work = async move {
            let mut wait = limit;
            while closed.sleep(wait).await.is_ok() {
                let (Some(this), Some(chat)) = (this.upgrade(), chat.upgrade()) else {
                    return;
                };
                if this.calls.is_busy(&chat.session_id) {
                    chat.touch();
                }
                wait = (chat.used() + limit).saturating_duration_since(Instant::now());
                if wait.is_zero() {
                    this.close(&chat.session_id).await;
                    return;
                }
            }
        };
        task::spawn("idle browser", Box::pin(work));
    }

    /// Ends the helper once no chat has had a browser for the whole time.
    fn end_when_idle(&self) {
        let Some(peer) = self.helper.running().filter(|_| self.chats.is_empty()) else {
            return;
        };
        let (this, limit) = (self.this.clone(), self.limits.helper);
        let ended = peer.ended.clone();
        drop(peer);
        let closing = Instant::now();
        *locked(&self.idle_since) = closing;
        let work = async move {
            if ended.sleep(limit).await.is_err() {
                return;
            }
            if let Some(this) = this.upgrade() {
                let used = || !this.chats.is_empty() || *locked(&this.idle_since) != closing;
                this.helper.end_unless(&used).await;
            }
        };
        task::spawn("idle browser helper", Box::pin(work));
    }

    /// Closes every browser and ends the helper. None opens after this.
    pub fn dispose(self: &Arc<Self>) -> BoxFuture<'static, ()> {
        let chats = self.chats.list().into_iter();
        let closing: Vec<_> = chats.map(|chat| self.close(&chat.session_id)).collect();
        let helper = Arc::clone(&self.helper);
        Box::pin(async move {
            for closed in closing {
                closed.await;
            }
            helper.dispose().await;
        })
    }
}
