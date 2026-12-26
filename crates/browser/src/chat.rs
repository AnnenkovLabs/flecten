//! The browser of one chat, as the core knows it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use fl_base::Abort;
use fl_base::js::Peer;
use fl_proto_services::browser_extensions::BrowserMode;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::profile::Waiting;
use crate::reply::{BrowserView, OpenedBy, Status};

pub(crate) struct Chat {
    pub session_id: String,
    pub mode: BrowserMode,
    pub extensions: bool,
    pub opened_by: OpenedBy,
    /// Profile id.
    pub profile: String,
    /// The helper that has the pages; set as soon as it runs.
    pub peer: OnceLock<Arc<Peer>>,
    /// Fires when the browser is closed.
    pub closed: Abort,
    now: Mutex<Now>,
}

struct Now {
    state: Option<Arc<Value>>,
    view: Option<BrowserView>,
    /// Pages it went to.
    navigations: i64,
    /// It opened while the logins were locked.
    locked: Option<Waiting>,
    /// Its sign-ins are not to be kept.
    discard: bool,
    used: Instant,
}

impl Chat {
    pub fn new(
        session_id: String,
        mode: BrowserMode,
        extensions: bool,
        opened_by: OpenedBy,
        profile: String,
    ) -> Arc<Self> {
        let now = Now {
            state: None,
            view: None,
            navigations: 0,
            locked: None,
            discard: false,
            used: Instant::now(),
        };
        Arc::new(Self {
            session_id,
            mode,
            extensions,
            opened_by,
            profile,
            peer: OnceLock::new(),
            closed: Abort::new(),
            now: Mutex::new(now),
        })
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn touch(&self) {
        self.now().used = Instant::now();
    }

    pub fn used(&self) -> Instant {
        self.now().used
    }

    pub fn state(&self) -> Option<Arc<Value>> {
        self.now().state.clone()
    }

    pub fn view(&self) -> Option<BrowserView> {
        self.now().view.clone()
    }

    pub fn url(&self) -> Option<String> {
        self.view().and_then(|view| view.url)
    }

    pub fn is_open(&self) -> bool {
        self.view().is_some_and(|view| view.status == Status::Open)
    }

    pub fn navigations(&self) -> i64 {
        self.now().navigations
    }

    /// Takes a state of the helper. One that this core cannot read changes nothing.
    pub fn told(&self, state: Arc<Value>, navigations: i64) {
        let Ok(view) = BrowserView::read(&state) else {
            return;
        };
        let mut now = self.now();
        now.state = Some(state);
        now.view = Some(view);
        now.navigations = navigations;
    }

    pub fn waiting(&self) -> Option<Waiting> {
        self.now().locked.clone()
    }

    pub fn set_waiting(&self, waiting: Option<Waiting>) {
        self.now().locked = waiting;
    }

    pub fn take_waiting(&self) -> Option<Waiting> {
        self.now().locked.take()
    }

    pub fn discard(&self) {
        self.now().discard = true;
    }

    pub fn is_discarded(&self) -> bool {
        self.now().discard
    }

    /// The state after the helper is gone, when it cannot tell it itself any more.
    pub fn ended(&self, status: &str, error: Option<&str>) -> Option<Arc<Value>> {
        let state = self.state()?;
        let mut state = state.as_object()?.clone();
        for gone in [
            "step",
            "handoff",
            "passkey",
            "offerSave",
            "install",
            "error",
        ] {
            state.remove(gone);
        }
        state.insert("status".into(), json!(status));
        state.insert("pages".into(), json!([]));
        state.insert("control".into(), json!("agent"));
        state.insert("agentWaits".into(), json!(false));
        if let Some(error) = error {
            state.insert("error".into(), json!(error));
        }
        let state = Arc::new(Value::Object(state));
        self.told(Arc::clone(&state), self.navigations());
        Some(state)
    }
}

/// The open browsers by chat.
#[derive(Default)]
pub(crate) struct Chats(Mutex<HashMap<String, Arc<Chat>>>);

impl Chats {
    fn all(&self) -> MutexGuard<'_, HashMap<String, Arc<Chat>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self, session_id: &str) -> Option<Arc<Chat>> {
        self.all().get(session_id).cloned()
    }

    pub fn list(&self) -> Vec<Arc<Chat>> {
        self.all().values().cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.all().is_empty()
    }

    pub fn add(&self, chat: &Arc<Chat>) {
        self.all().insert(chat.session_id.clone(), Arc::clone(chat));
    }

    pub fn take(&self, session_id: &str) -> Option<Arc<Chat>> {
        self.all().remove(session_id)
    }

    /// Forgets the chat's browser if it is still this one.
    pub fn drop_only(&self, chat: &Arc<Chat>) {
        let mut all = self.all();
        if all
            .get(&chat.session_id)
            .is_some_and(|held| Arc::ptr_eq(held, chat))
        {
            all.remove(&chat.session_id);
        }
    }
}
