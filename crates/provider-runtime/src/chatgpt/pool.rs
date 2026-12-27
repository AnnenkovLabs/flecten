//! The signed-in accounts and which of them serves. Selection is sticky: the active account
//! serves until it dies, which keeps its prompt cache warm, and the next one then stays even
//! after the first recovers. Only a usable account of a higher priority takes over.

mod accounts;
mod lease;
mod login;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use fl_base::time::now_ms;
use fl_base::{BoxFuture, Error, Result};
use fl_ports::{OnDrop, Subscription};
use fl_proto::chatgpt::{CHATGPT_PROVIDER_ID, ChatGptLogin, ChatGptPriority, ChatGptState};
use fl_provider_wire::{HeaderMap, clear_provider_rate_limits};

use super::account::account_view;
use super::limits::{AccountLimit, windows_from_headers};
use super::oauth::LoginFlow;
use super::store::{StoredAccount, StoredAccounts, read_accounts};

/// Where sign-in and requests go.
#[derive(Debug, Clone)]
pub struct ChatGptEndpoints {
    pub auth: String,
    pub api: String,
}

/// Constants on purpose: no setting may redirect the tokens. Only tests pass others.
pub const CHATGPT_ENDPOINTS: (&str, &str) =
    ("https://auth.openai.com", "https://chatgpt.com/backend-api");

impl Default for ChatGptEndpoints {
    fn default() -> Self {
        Self {
            auth: CHATGPT_ENDPOINTS.0.to_owned(),
            api: CHATGPT_ENDPOINTS.1.to_owned(),
        }
    }
}

/// What a request says when no account can serve it.
pub const SIGN_IN_MESSAGE: &str = "Sign in to ChatGPT in Settings.";
const USAGE_EVERY_MS: i64 = 60_000;

type Listener = Arc<dyn Fn(&ChatGptState) + Send + Sync>;

struct State {
    directory: Option<PathBuf>,
    endpoints: ChatGptEndpoints,
    /// The proxy of the ChatGPT provider, for the calls the pool makes itself.
    proxy: Option<String>,
    stored: StoredAccounts,
    /// Counts replacements of `stored`, so that a slow read does not undo a newer write.
    revision: u64,
    limits: HashMap<String, AccountLimit>,
    /// Accounts that refused a request without a limit: tried last until the time given.
    resting: HashMap<String, i64>,
    listeners: Vec<(u64, Listener)>,
    login: ChatGptLogin,
    flow: Option<(u64, LoginFlow)>,
    /// Numbers listeners and sign-ins.
    ids: u64,
    usage_at: i64,
}

impl State {
    fn view(&self) -> ChatGptState {
        let accounts = self
            .stored
            .accounts
            .iter()
            .map(|account| account_view(account, self.limits.get(&account.id)))
            .collect();
        ChatGptState {
            accounts,
            active_id: self.stored.active.clone(),
            login: self.login.clone(),
        }
    }

    fn replace(&mut self, stored: StoredAccounts) {
        self.stored = stored;
        self.revision += 1;
    }

    fn limited(&self, id: &str) -> bool {
        let limit = self.limits.get(id).and_then(|limit| limit.limited);
        limit.is_some_and(|(until, _)| until > now_ms() as f64)
    }

    /// By priority; within one, list order starting at the active account.
    fn order(&self) -> Vec<StoredAccount> {
        let accounts = &self.stored.accounts;
        let active = self.stored.active.as_deref();
        let at = accounts
            .iter()
            .position(|account| Some(account.id.as_str()) == active)
            .unwrap_or_default();
        let mut order: Vec<StoredAccount> = accounts[at..]
            .iter()
            .chain(&accounts[..at])
            .cloned()
            .collect();
        let now = now_ms();
        order.sort_by_key(|account| {
            if self
                .resting
                .get(&account.id)
                .is_some_and(|until| *until > now)
            {
                return 3;
            }
            match account.priority {
                Some(ChatGptPriority::BurnFirst) => 0,
                Some(ChatGptPriority::Preserve) => 2,
                Some(ChatGptPriority::Normal) | None => 1,
            }
        });
        order
    }

    fn usable(&self, account: &StoredAccount) -> bool {
        !account.is_signed_out() && !self.limited(&account.id)
    }
}

fn rate_key(id: &str) -> String {
    format!("{CHATGPT_PROVIDER_ID}:{id}")
}

/// The signed-in accounts of one directory. Clones share them.
#[derive(Clone)]
pub struct ChatGptPool(Arc<Mutex<State>>);

static POOL: LazyLock<ChatGptPool> = LazyLock::new(ChatGptPool::new);

/// The accounts of this process.
pub fn chatgpt_pool() -> &'static ChatGptPool {
    &POOL
}

impl Default for ChatGptPool {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatGptPool {
    /// An empty pool; `open` gives it a directory.
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(State {
            directory: None,
            endpoints: ChatGptEndpoints::default(),
            proxy: None,
            stored: StoredAccounts::default(),
            revision: 0,
            limits: HashMap::new(),
            resting: HashMap::new(),
            listeners: Vec::new(),
            login: ChatGptLogin::Idle,
            flow: None,
            ids: 0,
            usage_at: 0,
        })))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn notify(&self) {
        let (view, listeners) = {
            let state = self.lock();
            if state.listeners.is_empty() {
                return;
            }
            let listeners: Vec<Listener> = state
                .listeners
                .iter()
                .map(|(_, listener)| Arc::clone(listener))
                .collect();
            (state.view(), listeners)
        };
        for listener in listeners {
            listener(&view);
        }
    }

    fn directory(&self) -> Result<PathBuf> {
        let directory = self.lock().directory.clone();
        directory.ok_or_else(|| Error::invalid(SIGN_IN_MESSAGE))
    }

    /// Takes the accounts of a directory and reads their usage in the background.
    pub fn open(&self, directory: &Path, endpoints: ChatGptEndpoints) -> BoxFuture<'static, ()> {
        let pool = self.clone();
        let directory = directory.to_owned();
        Box::pin(async move {
            pool.cancel_login();
            {
                let mut state = pool.lock();
                state.directory = Some(directory.clone());
                state.endpoints = endpoints;
                state.limits.clear();
                state.resting.clear();
                state.usage_at = 0;
            }
            let stored = read_accounts(&directory).await;
            pool.lock().replace(stored);
            pool.notify();
            pool.refresh_usage_later();
        })
    }

    /// The base address of the model requests.
    pub fn codex_url(&self) -> String {
        format!("{}/codex", self.lock().endpoints.api)
    }

    pub(super) fn api_url(&self, path: &str) -> String {
        format!("{}/{path}", self.lock().endpoints.api)
    }

    /// Every token, so that logs and tool output can be cleaned of them.
    pub fn secrets(&self) -> Vec<String> {
        let state = self.lock();
        let accounts = state.stored.accounts.iter();
        accounts
            .flat_map(|a| [a.access_token.clone(), a.refresh_token.clone()])
            .collect()
    }

    /// Whether any account is signed in.
    pub fn signed_in(&self) -> bool {
        let state = self.lock();
        state.stored.accounts.iter().any(|a| !a.is_signed_out())
    }

    /// What the settings show.
    pub fn state(&self) -> ChatGptState {
        self.lock().view()
    }

    /// Calls `listener` after every change until the handle is dropped.
    pub fn subscribe(&self, listener: Arc<dyn Fn(&ChatGptState) + Send + Sync>) -> Subscription {
        let id = {
            let mut state = self.lock();
            state.ids += 1;
            let id = state.ids;
            state.listeners.push((id, listener));
            id
        };
        let pool = self.clone();
        OnDrop::new(Box::new(move || {
            pool.lock().listeners.retain(|(known, _)| *known != id);
        }))
    }

    /// Takes the usage windows from the headers of an answer.
    pub fn observe(&self, id: &str, headers: &HeaderMap) {
        let windows = windows_from_headers(headers);
        if windows.is_empty() {
            return;
        }
        {
            let mut state = self.lock();
            let known = state.limits.entry(id.to_owned()).or_default();
            if known.windows == windows {
                return;
            }
            known.windows = windows;
        }
        self.notify();
    }

    pub(super) fn set_limit(&self, id: &str, limit: AccountLimit) {
        let is_free = limit.limited.is_none();
        self.lock().limits.insert(id.to_owned(), limit);
        if is_free {
            clear_provider_rate_limits(&rate_key(id));
        }
        self.notify();
    }

    /// Whether the usage is due to be asked for again; asking counts from now.
    pub(super) fn take_usage_turn(&self) -> bool {
        let mut state = self.lock();
        let now = now_ms();
        let due = now - state.usage_at >= USAGE_EVERY_MS;
        if due {
            state.usage_at = now;
        }
        due
    }

    /// Every folder has its own process: accounts added in another one are only in storage.
    pub(super) async fn reload(&self) {
        let (directory, revision) = {
            let state = self.lock();
            (state.directory.clone(), state.revision)
        };
        let Some(directory) = directory else {
            return;
        };
        let stored = read_accounts(&directory).await;
        {
            let mut state = self.lock();
            // A write that finished meanwhile is newer than what was read.
            if state.revision != revision || state.stored == stored {
                return;
            }
            state.replace(stored);
        }
        self.notify();
    }

    fn refresh_usage_later(&self) {
        let pool = self.clone();
        fl_base::task::spawn(
            "chatgpt usage",
            Box::pin(async move { pool.refresh_usage().await }),
        );
    }
}
