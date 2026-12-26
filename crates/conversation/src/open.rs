//! Opens a chat, new or from its journal, in the shape its settings ask for.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fl_agent_services::{
    ConfigSource, MakeProvider, MakeReadTool, PromptStability, SessionModels, SystemPrompt,
    SystemPromptInput, system_prompt,
};
use fl_app_config::{ChatSandboxes, SandboxSession};
use fl_base::{Error, Result, task};
use fl_events::{Event, EventKind};
use fl_policy::restore_plan_hold;
use fl_ports::{
    CodeSymbols, LineSessions, ModelSelection, SessionHandle, SessionLogs, SessionOptions, Tool,
    Twin,
};
use fl_prompt::PromptSection;
use fl_proto::session_state::SessionPhase;
use fl_session::phase_from_event;
use fl_store::queue::restored_queue;

use crate::accounting::conversation_budget;
use crate::conversation::{ConfigureRoles, ConversationSetup, create_conversation};
use crate::guard::{AssertStays, Guarded};
use crate::options::{RoleInput, bind_to_sandbox, role_options};
use crate::parts::ChatParts;
use crate::single::{BindOptions, SingleSetup, create_single};

/// Tells the model of a chat that came from another computer what it has to know: the folder of the
/// project, the chat and the folder it works in. `None` for other chats. Blocks for one small file.
pub type MovedNotice = Arc<dyn Fn(&Path, &str, &Path) -> Result<Option<String>> + Send + Sync>;

/// The options of the chat with the id, or of a new one.
pub type ChatOptions = Arc<dyn Fn(Option<&str>) -> SessionOptions + Send + Sync>;

/// What the app opens the chats of a project with.
pub struct ChatOpener {
    /// Set in the home of Lines, where every chat is that of a line.
    pub lines: Option<Arc<dyn LineSessions>>,
    pub logs: Arc<dyn SessionLogs>,
    pub models: SessionModels,
    /// The options of a chat with the settings in force.
    pub options: ChatOptions,
    /// `None` for a chat that Twin never looks at.
    pub twin: Option<Arc<dyn Twin>>,
    /// `None` when the instructions of the project may not be read.
    pub project_root: Option<PathBuf>,
    pub stability: Arc<Mutex<PromptStability>>,
    pub config: ConfigSource,
    pub sections: Arc<dyn Fn() -> Vec<PromptSection> + Send + Sync>,
    /// Whether the repository is mapped by now.
    pub repo_map: Arc<dyn Fn() -> bool + Send + Sync>,
    pub symbols: Option<Arc<dyn CodeSymbols>>,
    pub sandboxes: Arc<ChatSandboxes>,
    pub assert_stays: AssertStays,
    pub moved_notice: MovedNotice,
    pub make_provider: MakeProvider,
    pub read_tool: MakeReadTool,
    /// `module` without the right to run anything, for the Talker.
    pub module_inspection: Arc<dyn Fn() -> Option<Arc<dyn Tool>> + Send + Sync>,
    pub parts: ChatParts,
}

/// Puts what the journal and the queue on the disk say into the options. Old and new journals give
/// the same phase after a restart.
async fn restore(options: &mut SessionOptions, session_id: &str, events: &[Event]) -> Result<()> {
    let queue = restored_queue(&options.cwd, session_id).await?;
    let mut phase = SessionPhase::Idle;
    let mut interrupted = false;
    for event in events {
        phase = phase_from_event(event, phase);
        match event.kind {
            EventKind::RunInterrupted { .. } => interrupted = true,
            EventKind::SessionStarted(_) => interrupted = false,
            _ => {}
        }
    }
    // Nothing runs in a chat that was just opened, even if the program died in the middle of a run.
    if matches!(phase, SessionPhase::Running | SessionPhase::Writing) {
        phase = SessionPhase::Stopped;
        interrupted = true;
    }
    options.session_id = Some(session_id.to_owned());
    options.initial_phase = Some(phase);
    options.interrupted = interrupted;
    if queue.is_some() {
        options.queue = queue;
    }
    Ok(())
}

/// The prompt of a chat that works in another folder than the project.
struct OwnPrompt {
    prompt: SystemPrompt,
    /// Prompt of the project that this one was made beside.
    project: Arc<str>,
}

impl ChatOpener {
    /// Opens a chat; `None` starts a new one.
    pub async fn open(self: &Arc<Self>, id: Option<&str>) -> Result<Arc<dyn SessionHandle>> {
        let own_id = match &self.lines {
            Some(lines) => Some(lines.session_of(id)?),
            None => id.map(str::to_owned),
        };
        let Some(id) = own_id else {
            return self.start((self.options)(None), Vec::new()).await;
        };
        self.models.load(&id).await?;
        let mut options = (self.options)(Some(&id));
        let journal = self.logs.read(&id).await?;
        let events: Vec<Event> = journal.iter().map(|entry| entry.event.clone()).collect();
        restore(&mut options, &id, &events).await?;
        restore_plan_hold(&id, &events);
        if let Some(lines) = &self.lines {
            options.task_budget = Some(conversation_budget(&options, &events));
            return lines.open(&id, options, journal).await;
        }
        let cwd = options.cwd.clone();
        Ok(Arc::new(Guarded {
            chat: self.start(options, events).await?,
            cwd,
            session_id: id,
            assert_stays: self.assert_stays.clone(),
        }))
    }

    async fn start(
        self: &Arc<Self>,
        options: SessionOptions,
        events: Vec<Event>,
    ) -> Result<Arc<dyn SessionHandle>> {
        if self.models.conversation(options.session_id.as_deref()) {
            let setup = ConversationSetup {
                events,
                twin: self.twin.clone(),
                configure: self.roles(&options),
                parts: self.parts.clone(),
                progress_interval: None,
                terminal_silence: None,
            };
            return create_conversation(options, setup).await;
        }
        let setup = SingleSetup {
            events,
            twin: self.twin.clone(),
            parts: self.parts.clone(),
            bind: self.binding(&options).await?,
        };
        create_single(options, setup).await
    }

    async fn scope(&self, options: &SessionOptions) -> Option<Arc<SandboxSession>> {
        let id = options.session_id.as_deref()?;
        let config = (self.config)();
        self.sandboxes.scope(&options.cwd, id, &config).await
    }

    async fn moved(&self, options: &SessionOptions, folder: &Path) -> Result<Option<String>> {
        let Some(id) = options.session_id.clone() else {
            return Ok(None);
        };
        let (notice, cwd) = (self.moved_notice.clone(), options.cwd.clone());
        let folder = folder.to_owned();
        let read = move || notice(&cwd, &id, &folder);
        task::blocking("moved chat", Box::new(read)).await
    }

    fn sections(&self, moved: Option<String>) -> Vec<PromptSection> {
        let mut sections = (self.sections)();
        sections.extend(moved.map(|text| PromptSection {
            id: Some("chat-moved".to_owned()),
            text,
            required: true,
            ..PromptSection::default()
        }));
        sections
    }

    fn roles(self: &Arc<Self>, options: &SessionOptions) -> ConfigureRoles {
        let new_reads = &self.parts.session.reads;
        let talker_reads = options.reads.clone().unwrap_or_else(|| new_reads());
        let worker_reads = new_reads();
        let app = self.clone();
        Arc::new(move |options, execute| {
            let app = app.clone();
            let (talker_reads, worker_reads) = (talker_reads.clone(), worker_reads.clone());
            Box::pin(async move {
                let scope = app.scope(&options).await;
                let folder = scope.as_ref().map_or(&options.cwd, |scope| &scope.cwd);
                let moved = app.moved(&options, folder).await?;
                let choice = options.session_id.as_deref();
                role_options(RoleInput {
                    choice: choice.and_then(|id| app.models.choice(id)),
                    config: (app.config)(),
                    scope,
                    sections: app.sections(moved),
                    execute,
                    project_root: app.project_root.clone(),
                    stability: app.stability.clone(),
                    repo_map: app.maps(),
                    symbols: app.symbols.clone(),
                    talker_reads,
                    worker_reads,
                    make_provider: app.make_provider.clone(),
                    read_tool: app.read_tool.clone(),
                    module_inspection: (app.module_inspection)(),
                    options,
                })
                .await
            })
        })
    }

    fn maps(&self) -> Option<bool> {
        (!(self.repo_map)()).then_some(false)
    }

    /// A chat of one agent in a worktree of its own, or one that came from another computer, has a
    /// prompt that the other chats of the project do not share. `None` for the others.
    async fn binding(self: &Arc<Self>, options: &SessionOptions) -> Result<Option<BindOptions>> {
        let scope = self.scope(options).await;
        let folder = scope.as_ref().map_or(&options.cwd, |scope| &scope.cwd);
        if scope.is_none() && self.moved(options, folder).await?.is_none() {
            return Ok(None);
        }
        let first = OwnPrompt {
            prompt: self.own_prompt(options, folder).await?,
            project: options.system.clone(),
        };
        let folder = folder.clone();
        let kept = Arc::new(tokio::sync::Mutex::new(first));
        let app = self.clone();
        Ok(Some(Arc::new(move |options| {
            let (app, kept, scope) = (app.clone(), kept.clone(), scope.clone());
            let folder = folder.clone();
            Box::pin(async move {
                let mut kept = kept.lock().await;
                let scope = app.scope(&options).await.or(scope);
                let mut problem: Option<Error> = None;
                if options.system != kept.project {
                    match app.own_prompt(&options, &folder).await {
                        Ok(prompt) => {
                            let project = options.system.clone();
                            *kept = OwnPrompt { prompt, project };
                        }
                        Err(error) => problem = Some(error),
                    }
                }
                let mut bound = options;
                kept.prompt.apply(&mut bound);
                if let Some(scope) = &scope {
                    bind_to_sandbox(&mut bound, scope);
                }
                (bound, problem)
            })
        })))
    }

    async fn own_prompt(&self, options: &SessionOptions, folder: &Path) -> Result<SystemPrompt> {
        let moved = self.moved(options, folder).await?;
        let config = self.models.config(options.session_id.as_deref());
        system_prompt(SystemPromptInput {
            sections: self.sections(moved),
            project_root: Some(self.project_root.clone()),
            symbols: self.symbols.clone(),
            reuse_git: true,
            repo_map: self.maps(),
            ..SystemPromptInput::new(folder.to_owned(), config, options.tools.clone())
        })
        .await
    }
}
