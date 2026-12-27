//! The browsers of one runtime: one for each chat, sharing the saved logins.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use fl_base::js::{Peer, Service};
use fl_base::{Abort, BoxFuture, Error, KeyedSerializer, Result, task};
use fl_browser_extensions::{Extensions, Fetch, HttpFetch, Installer};
use fl_browser_vault::{History, Library, PrivateData};
use fl_proto_services::browser_extensions::BrowserMode;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::BROWSER_FAILED;
use crate::answers::SignIns;
use crate::calls::{Alive, Call, Calls};
use crate::chat::{Chat, Chats};
use crate::helper::{Helper, RunningChromes, plain};
use crate::logins::Approve;
use crate::open::read;
use crate::programs::Programs;
use crate::reply::{BrowserEvent, BrowserReply, BrowserView, DevtoolsReply};

const NO_BROWSER: &str = "No browser is open. Call browser_open.";
/// How long one browser may take to close, its sign-ins saved.
pub(crate) const CLOSE: Duration = Duration::from_secs(30);

/// Hears of every change of a browser and of its pictures. It must return at once.
pub type OnBrowserEvent = Arc<dyn Fn(BrowserEvent) + Send + Sync>;

pub struct BrowserOptions {
    pub vault: Library,
    /// The browser folder: downloaded browsers, extensions and history.
    pub folder: PathBuf,
    /// The folder whose last used profile a browser opens with.
    pub project: Option<String>,
    pub emit: OnBrowserEvent,
    pub programs: Arc<dyn Programs>,
    /// Reaches the stores of extensions.
    pub fetch: Arc<dyn Fetch>,
    pub limits: BrowserLimits,
}

impl BrowserOptions {
    pub fn new(vault: Library, folder: PathBuf, emit: OnBrowserEvent) -> Self {
        Self {
            vault,
            programs: Arc::new(Installer::new(folder.clone())),
            folder,
            project: None,
            emit,
            fetch: Arc::new(HttpFetch),
            limits: BrowserLimits::default(),
        }
    }
}

/// When what nobody uses ends.
#[derive(Debug, Clone, Copy)]
pub struct BrowserLimits {
    /// The browser of a chat after its last use.
    pub chat: Duration,
    /// The helper process after the last browser closed.
    pub helper: Duration,
}

impl Default for BrowserLimits {
    fn default() -> Self {
        Self {
            chat: Duration::from_secs(60 * 60),
            helper: Duration::from_secs(5 * 60),
        }
    }
}

/// What a page tool needs of the tool layer.
#[derive(Clone, Default)]
pub struct CallOptions {
    /// Where files that the page offers are saved.
    pub folder: PathBuf,
    /// Shows that a call waiting for the person is not stuck.
    pub alive: Option<Alive>,
    /// Asks the person before a saved login is used. Without it such a login is refused.
    pub approve: Option<Approve>,
}

pub struct BrowserService {
    pub vault: Library,
    pub extensions: Extensions,
    pub history: History,
    /// What the model sees in place of the person's values, and the way back.
    pub privacy: PrivateData,
    pub(crate) folder: PathBuf,
    pub(crate) project: Option<String>,
    pub(crate) emit: OnBrowserEvent,
    pub(crate) programs: Arc<dyn Programs>,
    pub(crate) helper: Arc<Helper>,
    pub(crate) chats: Chats,
    pub(crate) calls: Calls,
    pub(crate) opening: KeyedSerializer,
    /// The tools of a chat, one after the other.
    pub(crate) tools: KeyedSerializer,
    /// Passwords that went into a page of a chat, to be kept out of its results.
    pub(crate) secrets: Mutex<HashMap<String, HashSet<String>>>,
    /// Logins the person let a chat use, by chat and login.
    pub(crate) approved: Mutex<HashSet<(String, String)>>,
    /// What pages were signed in to while the vault was locked, until it is opened.
    pub(crate) unkept: Mutex<Vec<SignIns>>,
    pub(crate) guided: Mutex<HashSet<(BrowserMode, String)>>,
    pub(crate) pruned: AtomicBool,
    /// When the last browser closed.
    pub(crate) idle_since: Mutex<Instant>,
    pub(crate) limits: BrowserLimits,
    pub(crate) this: Weak<Self>,
    /// The extensions hold it only as long as this does.
    _retire: Arc<dyn Fn() + Send + Sync>,
}

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl BrowserService {
    /// Starts nothing yet.
    pub fn new(options: BrowserOptions) -> Arc<Self> {
        let BrowserOptions {
            vault,
            folder,
            project,
            emit,
            programs,
            fetch,
            limits,
        } = options;
        let helper = Arc::new(Helper::default());
        let chromes = Arc::new(RunningChromes(Arc::clone(&helper)));
        let extensions = Extensions::new(&folder, fetch, chromes);
        let retiring = Arc::clone(&helper);
        let retire: Arc<dyn Fn() + Send + Sync> =
            Arc::new(move || retiring.notify("engine.retire", json!({})));
        extensions.on_restart_needed(&retire);
        let settings = vault.clone();
        // Reading the setting fails while the vault is locked: nothing is recorded or dropped then.
        let days = Arc::new(move || -> BoxFuture<'static, Result<u32>> {
            let privacy = settings.privacy();
            Box::pin(async move { Ok(privacy.await?.history_days) })
        });
        Arc::new_cyclic(|this| Self {
            history: History::new(&folder, days),
            privacy: PrivateData::new(Arc::new(vault.clone())),
            vault,
            extensions,
            folder,
            project,
            emit,
            programs,
            helper,
            chats: Chats::default(),
            calls: Calls::default(),
            opening: KeyedSerializer::new(),
            tools: KeyedSerializer::new(),
            secrets: Mutex::default(),
            approved: Mutex::default(),
            unkept: Mutex::default(),
            guided: Mutex::default(),
            pruned: AtomicBool::new(false),
            idle_since: Mutex::new(Instant::now()),
            limits,
            this: this.clone(),
            _retire: retire,
        })
    }

    /// The chat's browser, which counts as used now.
    pub(crate) fn chat(&self, session_id: &str) -> Option<Arc<Chat>> {
        let chat = self.chats.get(session_id)?;
        chat.touch();
        Some(chat)
    }

    /// The state of the chat's browser, as the window shows it.
    pub fn state(&self, session_id: &str) -> Option<Arc<Value>> {
        self.chat(session_id)?.state()
    }

    pub fn view(&self, session_id: &str) -> Option<BrowserView> {
        self.chat(session_id)?.view()
    }

    /// The helper, started when none runs.
    pub(crate) fn host(&self) -> Result<Arc<Peer>> {
        let service: Weak<dyn Service> = self.this.clone();
        let (peer, new) = self.helper.start(service)?;
        if new {
            let (this, watched) = (self.this.clone(), Arc::downgrade(&peer));
            let ended = peer.ended.cancelled();
            let work = async move {
                ended.await;
                if let (Some(this), Some(peer)) = (this.upgrade(), watched.upgrade()) {
                    this.helper_ended(&peer);
                }
            };
            task::spawn("browser helper", Box::pin(work));
        }
        Ok(peer)
    }

    pub(crate) async fn ask(
        &self,
        chat: &Chat,
        method: &str,
        params: Value,
        signal: &Abort,
    ) -> Result<Value> {
        self.ask_with(chat, method, params, signal, CallOptions::default())
            .await
    }

    pub(crate) async fn ask_with(
        &self,
        chat: &Chat,
        method: &str,
        params: Value,
        signal: &Abort,
        options: CallOptions,
    ) -> Result<Value> {
        chat.touch();
        let Some(peer) = chat.peer.get() else {
            return Err(Error::invalid(NO_BROWSER));
        };
        if peer.ended.is_aborted() {
            return Err(plain(peer, Error::new(BROWSER_FAILED, String::new())));
        }
        let call = Call {
            session_id: chat.session_id.clone(),
            profile: chat.profile.clone(),
            signal: signal.clone(),
            alive: options.alive,
            approve: options.approve,
            logins: Mutex::default(),
        };
        self.calls.request(peer, call, method, params).await
    }

    fn open_chat(&self, session_id: &str) -> Option<Arc<Chat>> {
        self.chat(session_id).filter(|chat| chat.is_open())
    }

    /// Runs one of `go`, `look`, `read`, `act`, `tabs`, `shot` and `login` on the chat's browser.
    pub fn call(
        self: &Arc<Self>,
        session_id: &str,
        name: &str,
        args: Value,
        signal: &Abort,
        options: CallOptions,
    ) -> BoxFuture<'static, Result<BrowserReply>> {
        let params = json!({
            "sessionId": session_id, "name": name, "args": args, "folder": options.folder,
        });
        let (this, chat) = (Arc::clone(self), self.open_chat(session_id));
        let signal = signal.clone();
        Box::pin(async move {
            signal.check()?;
            let Some(chat) = chat else {
                return Ok(BrowserReply {
                    url: "about:blank".into(),
                    error: Some(NO_BROWSER.into()),
                    ..BrowserReply::default()
                });
            };
            let reply = this.ask_with(&chat, "browser.call", params, &signal, options);
            read(reply.await?)
        })
    }

    /// Runs a tool of the devtools mode: `script`, `console`, `network`, `mock`, `emulate`,
    /// `styles`, `performance`, `memory` or `audit`.
    pub fn devtools(
        self: &Arc<Self>,
        session_id: &str,
        tool: &str,
        args: Value,
        signal: &Abort,
        options: CallOptions,
    ) -> BoxFuture<'static, Result<DevtoolsReply>> {
        let params = json!({
            "sessionId": session_id, "tool": tool, "args": args, "folder": options.folder,
        });
        let (this, chat) = (Arc::clone(self), self.open_chat(session_id));
        let signal = signal.clone();
        Box::pin(async move {
            signal.check()?;
            let chat = chat.ok_or_else(|| Error::invalid(NO_BROWSER))?;
            let reply = this.ask_with(&chat, "browser.devtools", params, &signal, options);
            read(reply.await?)
        })
    }
}
