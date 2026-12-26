//! The terminals of the workspace window: the person's own tabs and a mirror of every terminal of
//! an agent, over one stream of events.

mod command;
mod shells;
mod tab;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use fl_base::redact::RedactionStream;
use fl_base::time::now_ms;
use fl_base::{BoxFuture, Error, Result, strings};
use fl_events::event::RunRole;
use fl_exec::{
    TerminalManager, detect_default_user_shell, list_shell_profiles, program_running, shell_name,
};
use fl_ports::{
    CloseTerminal, KillSignal, OnDrop, Subscription, TerminalLifecycle, TerminalSession,
    TerminalSettings, TerminalStart, Terminals,
};
use fl_proto::Validate;
use fl_proto::terminal::{
    IdeTerminalAction, IdeTerminalInput, IdeTerminalResponse, TerminalOwner, TerminalProfile,
    TerminalRole, TerminalStreamEvent, TerminalTabInfo,
};
use indexmap::IndexMap;
use serde_json::Value;

use tab::{Tab, leaves_draft};

const COALESCE: Duration = Duration::from_millis(6);
const MIN_SCROLLBACK: u32 = 5000;
/// The tab a command without an id means.
const DEFAULT_ID: &str = "ide";

type Listener = Arc<dyn Fn(&TerminalStreamEvent) + Send + Sync>;

#[derive(Default)]
struct State {
    tabs: IndexMap<String, Tab>,
    listeners: Vec<(u64, Listener)>,
    next_listener: u64,
    next_user: u64,
    next_binding: u64,
}

impl State {
    /// Sent under the lock, so events keep their order. A listener must return at once and must not
    /// call back into the terminal.
    fn emit(&self, event: &TerminalStreamEvent) {
        for (_, listener) in &self.listeners {
            listener(event);
        }
    }

    fn infos(&self) -> Vec<TerminalTabInfo> {
        let mut tabs: Vec<TerminalTabInfo> = self.tabs.values().map(Tab::info).collect();
        tabs.sort_by_key(|tab| tab.created_at);
        tabs
    }

    fn flush(&mut self, id: &str) {
        if let Some(event) = self.tabs.get_mut(id).and_then(Tab::take_pending) {
            self.emit(&event);
        }
    }
}

struct Inner {
    cwd: PathBuf,
    settings: Arc<dyn Fn() -> TerminalSettings + Send + Sync>,
    manager: TerminalManager,
    state: Mutex<State>,
    runtime: tokio::runtime::Handle,
}

/// A terminal an agent just opened.
struct AgentShell {
    session_id: String,
    role: Option<RunRole>,
    pty_id: String,
    title: Option<String>,
    session: Arc<dyn TerminalSession>,
    close: CloseTerminal,
}

/// Cloning shares the tabs.
#[derive(Clone)]
pub struct IdeTerminal(Arc<Inner>);

fn role_of(role: RunRole) -> TerminalRole {
    match role {
        RunRole::Talker => TerminalRole::Talker,
        RunRole::Worker => TerminalRole::Worker,
    }
}

fn title_of(title: Option<&str>) -> Option<String> {
    title
        .map(strings::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_owned)
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn profiles(&self) -> Vec<TerminalProfile> {
        list_shell_profiles(Some(&(self.settings)().shell))
    }

    fn emit_tabs(&self) {
        let profiles = self.profiles();
        let state = self.state();
        state.emit(&TerminalStreamEvent::Tabs {
            tabs: state.infos(),
            profiles,
        });
    }

    /// Listens to the shell of a tab that is in the state already.
    fn bind(self: &Arc<Self>, id: &str, session: &Arc<dyn TerminalSession>) {
        let binding = {
            let mut state = self.state();
            state.next_binding += 1;
            let binding = state.next_binding;
            if let Some(tab) = state.tabs.get_mut(id) {
                tab.binding = binding;
                tab.session = Some(session.clone());
            }
            binding
        };
        let weak = Arc::downgrade(self);
        let tab_id = id.to_owned();
        let subscription = session.on_event(Arc::new(move |event| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let ended = {
                let mut state = inner.state();
                let Some(tab) = state
                    .tabs
                    .get_mut(&tab_id)
                    .filter(|tab| tab.binding == binding)
                else {
                    return;
                };
                let (send, waits) = tab.follow(event);
                if waits && !tab.flushing {
                    tab.flushing = true;
                    inner.flush_later(&tab_id);
                }
                for event in &send {
                    state.emit(event);
                }
                !send.is_empty()
            };
            if ended {
                inner.emit_tabs();
            }
        }));
        if let Some(tab) = self
            .state()
            .tabs
            .get_mut(id)
            .filter(|tab| tab.binding == binding)
        {
            tab.subscription = Some(subscription);
        }
    }

    fn flush_later(self: &Arc<Self>, id: &str) {
        let weak = Arc::downgrade(self);
        let id = id.to_owned();
        self.runtime.spawn(async move {
            tokio::time::sleep(COALESCE).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let mut state = inner.state();
            if let Some(tab) = state.tabs.get_mut(&id) {
                tab.flushing = false;
            }
            state.flush(&id);
        });
    }

    fn start_shell(
        &self,
        id: &str,
        cwd: &Path,
        shell: &str,
        cols: u32,
        rows: u32,
    ) -> Result<Arc<dyn TerminalSession>> {
        let settings = (self.settings)();
        let scrollback = settings.scrollback.max(MIN_SCROLLBACK);
        self.manager.configure(settings);
        let size = |value: u32| Some(u16::try_from(value).unwrap_or(u16::MAX));
        let start = TerminalStart {
            cwd: cwd.to_owned(),
            shell: Some(shell.to_owned()),
            cols: size(cols),
            rows: size(rows),
            ansi: Some(true),
            interactive: true,
            scrollback: Some(scrollback),
            ..TerminalStart::default()
        };
        self.manager.create(id, start)
    }

    /// A tab of the person with a new shell; the caller tells the window.
    fn open_tab(
        self: &Arc<Self>,
        mut tab: Tab,
        cwd: &Path,
        shell: &str,
        title: Option<String>,
    ) -> Result<String> {
        let id = tab.id.clone();
        let session = self.start_shell(&id, cwd, shell, tab.cols, tab.rows)?;
        let resolved = session.shell_path();
        tab.shell = if resolved.is_empty() { shell } else { resolved }.to_owned();
        tab.cwd = cwd.to_string_lossy().into_owned();
        if tab.title.is_empty() {
            tab.custom_title = title.is_some();
            let name = shell_name(&tab.shell);
            let name = if name.is_empty() { "shell" } else { name };
            tab.title = title.unwrap_or_else(|| name.to_owned());
        }
        tab.running = session.snapshot().running;
        self.state().tabs.insert(id.clone(), tab);
        self.bind(&id, &session);
        Ok(id)
    }

    fn create(self: &Arc<Self>, command: &IdeTerminalInput, id: Option<&str>) -> Result<String> {
        let id = match id.or(command.id.as_deref()) {
            Some(id) => id.to_owned(),
            None => {
                let mut state = self.state();
                state.next_user += 1;
                format!("user-{}", state.next_user)
            }
        };
        let shell = command
            .shell
            .clone()
            .unwrap_or_else(|| detect_default_user_shell(Some(&(self.settings)().shell)));
        let cwd = command
            .cwd
            .as_ref()
            .map_or_else(|| self.cwd.clone(), PathBuf::from);
        let mut tab = Tab::new(id.clone(), id, TerminalOwner::User);
        (tab.cols, tab.rows) = (command.cols, command.rows);
        self.open_tab(tab, &cwd, &shell, title_of(command.title.as_deref()))
    }

    fn reply(&self, id: &str, cursor: u64, include_data: bool) -> IdeTerminalResponse {
        let profiles = self.profiles();
        let state = self.state();
        let Some(tab) = state.tabs.get(id) else {
            return empty_reply(state.infos(), profiles);
        };
        let (data, reset) = tab.buffer.since(cursor);
        IdeTerminalResponse {
            data: if include_data {
                data.to_owned()
            } else {
                String::new()
            },
            cursor: tab.buffer.end(),
            epoch: tab.epoch,
            reset,
            running: tab.running_now(),
            tab: Some(tab.info()),
            tabs: Some(state.infos()),
            profiles: Some(profiles),
        }
    }

    /// The id of the tab a command means; `create` opens a missing one.
    fn resolve(
        self: &Arc<Self>,
        command: &IdeTerminalInput,
        create: bool,
    ) -> Result<Option<String>> {
        let id = command.id.as_deref().unwrap_or(DEFAULT_ID);
        if self.state().tabs.contains_key(id) {
            return Ok(Some(id.to_owned()));
        }
        if !create {
            return Ok(None);
        }
        let id = self.create(command, Some(id))?;
        self.emit_tabs();
        Ok(Some(id))
    }
}

fn agent_tab_id(session_id: &str, pty_id: &str) -> String {
    format!("agent:{session_id}:{pty_id}")
}

fn empty_reply(tabs: Vec<TerminalTabInfo>, profiles: Vec<TerminalProfile>) -> IdeTerminalResponse {
    IdeTerminalResponse {
        data: String::new(),
        cursor: 0,
        epoch: 0,
        reset: false,
        running: false,
        tab: None,
        tabs: Some(tabs),
        profiles: Some(profiles),
    }
}

impl IdeTerminal {
    /// `settings` gives the terminal settings as they are now. Must be called inside a tokio
    /// runtime.
    pub fn new(cwd: PathBuf, settings: Arc<dyn Fn() -> TerminalSettings + Send + Sync>) -> Self {
        let manager = TerminalManager::new(settings());
        Self(Arc::new(Inner {
            cwd,
            settings,
            manager,
            state: Mutex::default(),
            runtime: tokio::runtime::Handle::current(),
        }))
    }

    pub fn subscribe(&self, listener: Listener) -> Subscription {
        let id = {
            let mut state = self.0.state();
            state.next_listener += 1;
            let id = state.next_listener;
            state.listeners.push((id, listener));
            id
        };
        let weak: Weak<Inner> = Arc::downgrade(&self.0);
        OnDrop::new(Box::new(move || {
            if let Some(inner) = weak.upgrade() {
                inner.state().listeners.retain(|(other, _)| *other != id);
            }
        }))
    }

    pub fn profiles(&self) -> Vec<TerminalProfile> {
        self.0.profiles()
    }

    pub fn tabs(&self) -> Vec<TerminalTabInfo> {
        self.0.state().infos()
    }

    /// Mirrors a terminal an agent opened or closed. `secrets` are masked in its output.
    pub fn attach_agent(&self, event: TerminalLifecycle, secrets: &[String]) {
        match event {
            TerminalLifecycle::Created {
                session_id,
                role,
                id,
                title,
                session,
                close,
            } => {
                let agent = AgentShell {
                    session_id,
                    role,
                    pty_id: id,
                    title,
                    session,
                    close,
                };
                self.0.attach(agent, secrets);
            }
            TerminalLifecycle::Closed { session_id, id, .. } => {
                let id = agent_tab_id(&session_id, &id);
                {
                    let mut state = self.0.state();
                    state.flush(&id);
                    if state.tabs.shift_remove(&id).is_none() {
                        return;
                    }
                }
                self.0.emit_tabs();
            }
        }
    }

    /// Runs the `ide.terminal` command.
    pub fn command(&self, input: Value) -> BoxFuture<'static, Result<IdeTerminalResponse>> {
        let inner = self.0.clone();
        Box::pin(async move {
            let mut command: IdeTerminalInput = crate::command(input, "terminal command")?;
            command
                .validate("")
                .map_err(|issue| Error::invalid(format!("Invalid terminal command: {issue}")))?;
            inner.command(command).await
        })
    }

    pub fn dispose(&self) -> BoxFuture<'static, ()> {
        {
            let mut state = self.0.state();
            state.tabs.clear();
            state.listeners.clear();
        }
        self.0.manager.close_all()
    }
}
