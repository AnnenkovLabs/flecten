//! Builds what works on top of the open project: tools, agents, source control, led chats and Lines.

use crate::commands::VrScenes;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};

use fl_agent_services::{RunSpend, SmallTasks};
use fl_agent_tools::{AgentHost, AgentPorts};
use fl_app_config::{ChatGptService, ChatSandboxes, ProviderAutoRefresh, ProviderOps};
use fl_base::{BoxFuture, Result};
use fl_browser::BrowserService;
use fl_daemon_remote::SystemAwake;
use fl_modules::ModuleFolderReader;
use fl_observability::DiagnosticsRuntime;
use fl_orchestration::ChatService;
use fl_ports::EventListener;
use fl_review::VoiceService;
use fl_session_host::{ForgetSession, MessageBranches, SavedSessions};

use super::browser::browser;
use super::host::ExtensionHost;
use super::open::{is_headless, is_lines_home, open};
use super::options::AppOptions;
use super::parts::{
    attachments, child_agents, led_chats, lines_home, review, settings, source_control, trusted,
    twin,
};
use super::prompt::Project;
use super::session_options::ChatSettings;
use super::{AppService, SourceControl};
use crate::live::Live;
use crate::ports::chat_parts::chat_parts;
use crate::ports::pull_reads::GitHubReads;
use crate::ports::server_link::ServerLink;
use crate::ports::speech::Speech;
use crate::tools::{Pulls, ToolCatalog, ToolSources};

impl AppService {
    /// Opens the project. Must be called inside the tokio runtime.
    pub fn open(options: AppOptions) -> BoxFuture<'static, Result<Arc<Self>>> {
        Box::pin(Self::assemble(options))
    }

    async fn assemble(mut options: AppOptions) -> Result<Arc<Self>> {
        let is_lines = is_lines_home();
        if is_lines {
            options.project_root = None;
        }
        // Chats lead chats only where a person can open them: not in Lines or a headless run.
        let leads = !is_lines && !is_headless();
        let opened = open(&options).await?;
        let (state, pool) = (opened.state.clone(), opened.state.pool.clone());
        let parts = chat_parts(opened.origins.clone(), trusted(&state));

        let publish = pool.clone();
        let small_tasks = Arc::new(SmallTasks::new(
            settings(&state),
            state.make.clone(),
            state.logs.clone(),
            Arc::new(move |event| publish.publish(event)),
        ));
        let source = state
            .project_root
            .as_deref()
            .map(|root| source_control(&state, &small_tasks, root));
        let led = leads.then(|| Arc::new(led_chats(&state, &small_tasks, source.as_ref())));
        let agent_host = AgentHost::new(AgentPorts {
            shell: fl_tools_shell::bash_shell(),
            modules: Arc::new(ModuleFolderReader),
            lines: Arc::new(ServerLink::of_process()),
            awake: Arc::new(SystemAwake),
        });
        let browser = browser(&options);
        let pulls = source
            .as_ref()
            .filter(|_| opened.has_remote)
            .map(|source| -> Pulls {
                let reads = GitHubReads {
                    cwd: state.cwd.clone(),
                };
                (Arc::new(source.pulls.clone()), Arc::new(reads))
            });
        let catalog = ToolCatalog::new(ToolSources {
            atlas: opened.atlas.clone(),
            pulls,
            chats: led.clone(),
            host: leads.then(|| agent_host.clone()),
            browser: browser.clone(),
            module: state.modules.runtime().tool(),
        })?;
        let (config, extensions) = (state.config.get(), opened.extensions.get());
        state.tools.set(catalog.registry(&config, &extensions));
        let children = Arc::new(child_agents(&state, &parts.session));
        let roles = super::refresh::read_subagents(&state, &children).await?;
        let project = Project {
            cwd: &state.cwd,
            root: state.project_root.clone(),
            config,
            extensions: &extensions,
            tools: state.tools.get(),
        };
        let (twin, prompt) = tokio::join!(
            twin(&state, &parts.session),
            project.prompt(false, Some(false))
        );
        let prompt = Arc::new(prompt?);
        state
            .stability
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .seed(&prompt, state.tools.get().as_ref());
        state.prompt.set(prompt);

        let lines = if is_lines {
            Some(lines_home(&options, &opened, &parts)?)
        } else {
            None
        };
        let spend = Arc::new(Mutex::new(RunSpend::default()));
        let forget = forget(&state, &spend, source.clone(), led.clone(), &browser);
        let events = pool.subscribe(follow(
            &state,
            &spend,
            (!is_lines).then(|| small_tasks.clone()),
        ));
        let policy = state.config.clone();
        let saved = SavedSessions::new(
            state.cwd.clone(),
            Arc::new(move || {
                let mut sessions = policy.get().sessions;
                if is_lines {
                    // A line keeps its chats for as long as it lives.
                    sessions.retention_days = u64::MAX;
                    sessions.trash_days = u64::MAX;
                    sessions.max_sessions = u64::MAX;
                }
                sessions
            }),
            pool.clone(),
            state.logs.clone(),
            forget,
        );
        let diagnostics = Arc::new(DiagnosticsRuntime::new(&state.cwd));
        let report = diagnostics.clone();
        let app = Arc::new(Self {
            extension_app: Arc::new(ExtensionHost {
                host: opened.host.clone(),
                extensions: opened.extensions.clone(),
                cards: state.skills.cards.clone(),
            }),
            voice: VoiceService::new(settings(&state), Arc::new(Speech(state.config.clone()))),
            vr: VrScenes::default(),
            review: review(&state, &children),
            twin: Arc::new(twin),
            chatgpt: ChatGptService::new(opened.host.clone(), options.on_refresh.clone()),
            providers: ProviderOps::new(&state.cwd, opened.host.clone(), opened.registry),
            provider_refresh: ProviderAutoRefresh::new(
                &state.cwd,
                opened.host.clone(),
                options.on_refresh,
                Arc::new(move |event| report.record(&event)),
            ),
            branches: MessageBranches {
                pool: pool.clone(),
                logs: state.logs.clone(),
                atlas: Some(opened.atlas.clone()),
                prepare: attachments(&state),
            },
            sandboxes: Arc::new(ChatSandboxes::default()),
            state,
            host: opened.host,
            extensions: opened.extensions,
            pool,
            origins: opened.origins,
            atlas: opened.atlas,
            small_tasks,
            saved,
            led,
            agent_host,
            browser,
            source,
            lines,
            catalog,
            children,
            parts,
            spend,
            find_skills: opened.find_skills,
            cards: opened.cards,
            roles: Live::new(roles),
            diagnostics,
            repo_map_ready: AtomicBool::new(false),
            writes: opened.writes,
            refreshes: fl_base::Serializer::new(),
            pruning: Mutex::new(Some(opened.pruning)),
            events: Mutex::new(Some(events)),
        });
        app.host.link.close(&app);
        if let Some(home) = &app.lines {
            home.runtime.init().await?;
        }
        let extension_app: Arc<dyn fl_mcp_host::ExtensionApp> = app.extension_app.clone();
        app.servers().listen(Arc::downgrade(&extension_app));
        Ok(app)
    }
}

/// Learns from the events of the chats. Lines name and choose for themselves.
fn follow(
    state: &Arc<ChatSettings>,
    spend: &Arc<Mutex<RunSpend>>,
    small_tasks: Option<Arc<SmallTasks>>,
) -> EventListener {
    let (state, spend) = (state.clone(), spend.clone());
    Arc::new(move |event| {
        spend
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .note(event);
        state.models.note(event);
        let Some(small_tasks) = &small_tasks else {
            return;
        };
        small_tasks.note(event);
        state.skills.scout.note(event);
        let prompt = state.prompt.get();
        let mut stability = state
            .stability
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        stability.note(event, &prompt);
    })
}

/// Frees what the parts keep of a chat that is gone.
fn forget(
    state: &Arc<ChatSettings>,
    spend: &Arc<Mutex<RunSpend>>,
    source: Option<SourceControl>,
    led: Option<Arc<ChatService>>,
    browser: &Arc<BrowserService>,
) -> ForgetSession {
    let (state, spend, browser) = (state.clone(), spend.clone(), browser.clone());
    Arc::new(move |id| {
        state
            .stability
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .forget(&id);
        state.models.forget(&id);
        spend
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .delete(&id);
        let (source, led) = (source.clone(), led.clone());
        let closed = browser.close(&id);
        Box::pin(async move {
            let pulls = async {
                if let Some(source) = &source {
                    drop(source.pulls.forget(&id).await);
                }
            };
            let chats = async {
                if let Some(led) = &led {
                    drop(led.forget(&id).await);
                }
            };
            tokio::join!(pulls, chats, closed);
        })
    })
}
