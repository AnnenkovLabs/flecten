//! Opens a project. What does not depend on each other opens at the same time, and what a first
//! answer does not need goes on behind it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fl_agent_services::{
    MakeProvider, PromptStability, SessionModels, SystemPrompt, Translation, tool_limits,
};
use fl_app_config::{
    ShellSnapshots, config_secrets, hydrate_models, open_chatgpt, prune_checkpoints,
};
use fl_atlas::Atlas;
use fl_base::foreign_git::set_git_trust;
use fl_base::paths::ProjectTrust;
use fl_base::{Abort, Result, Serializer, env, task};
use fl_checkpoints::CheckpointStore;
use fl_config::HarnessConfig;
use fl_exec::sandbox::exclude_state;
use fl_mcp_host::{
    AppExtensions, ExtensionRuntime, active_skills, create_extensions, deferred_extensions,
    discover_app_skills,
};
use fl_modules::{ModuleService, ModuleServiceOptions};
use fl_orchestration::LedCaps;
use fl_policy::{Remember, RuleEngine};
use fl_ports::{MemoryPort as _, ModuleSessionPort as _, SessionPool, SkillCardStorage};
use fl_provider_runtime::ProviderRegistry;
use fl_session_host::{LineOrigins, Pool, SessionStorage};
use fl_skills::{SkillActivations, SkillFinder, SkillService, SkillServicePorts};
use fl_store::pages::KnownSecrets;
use fl_store::project_trust::project_trust;
use fl_store::skill_cards::SkillCardStore;
use fl_tools_session::{Registry, RegistryOptions};
use fl_workspace::{IdeTerminal, has_remote};
use tokio::task::JoinHandle;

use super::commands::SlashCommands;
use super::commit::{authority, boundary, read_config};
use super::factory::ChatFactory;
use super::host::{AppHost, Link};
use super::models::{
    SkillPorts, configured, provider_maker, provider_registry, read_tool_maker, translator_maker,
};
use super::options::AppOptions;
use super::parts::cap_engine;
use super::refresh::skill_root;
use super::session_options::{ChatSettings, user_terminal_settings};
use crate::live::Live;
use crate::ports::dictionary::ProjectDictionary;
use crate::ports::memory::ProjectMemory;
use crate::ports::permission_persistence::remember_rules;
use crate::ports::shell_words::ShellWords;

/// Whether this process runs the home of Lines.
pub(crate) fn is_lines_home() -> bool {
    env::text("FLECTEN_LINES").as_deref() == Some("1")
}

/// Whether nobody can answer questions or open chats: a run of the command line.
pub(crate) fn is_headless() -> bool {
    env::text("FLECTEN_CLI_HEADLESS").as_deref() == Some("1")
}

/// What was opened first, for the parts that are built on it.
pub(super) struct Opened {
    pub state: Arc<ChatSettings>,
    pub registry: ProviderRegistry,
    pub host: Arc<AppHost>,
    pub origins: Arc<LineOrigins>,
    pub atlas: Arc<Atlas>,
    pub extensions: Live<AppExtensions>,
    pub cards: Arc<dyn SkillCardStorage>,
    pub find_skills: SkillFinder,
    pub writes: Serializer,
    pub pruning: JoinHandle<()>,
    /// Whether the project has a remote, so pull requests make sense.
    pub has_remote: bool,
}

/// Saves what the user allows for good. The rules are in force already, so nothing is built anew.
fn remember(cwd: PathBuf, config: Live<Arc<HarnessConfig>>, writes: Serializer) -> Remember {
    Arc::new(move |rules, signal| {
        let (cwd, config, abort) = (cwd.clone(), config.clone(), signal.clone());
        let work = async move {
            if let Some(next) = remember_rules(&cwd, &config.get(), rules, signal).await? {
                config.set(Arc::new(next));
            }
            Ok(())
        };
        writes.run("rules", Box::pin(work), &abort)
    })
}

fn storage(cwd: &Path, secrets: KnownSecrets, modules: &Arc<ModuleService>) -> SessionStorage {
    let (services, prepare) = (modules.clone(), modules.clone());
    SessionStorage::new(
        cwd.to_owned(),
        secrets,
        Arc::new(move || services.runtime().services(None)),
        Arc::new(move || {
            let modules = prepare.clone();
            Box::pin(async move { modules.runtime().prepare_project(&Abort::new()).await })
        }),
    )
}

async fn remote_of(root: Option<PathBuf>) -> bool {
    match root {
        Some(root) => has_remote(root).await,
        None => false,
    }
}

/// Reads everything that a chat of the project needs. The tools, the subagents and the prompt come
/// later, because they are made from parts that need the chats.
pub(super) async fn open(options: &AppOptions) -> Result<Opened> {
    let (cwd, root) = (options.cwd.as_path(), options.project_root.clone());
    let registry = provider_registry();
    let make: MakeProvider = match options.provider.clone() {
        Some(provider) => Arc::new(move |_, _| Ok(provider.clone())),
        None => provider_maker(registry.clone()),
    };
    let config = Live::new(read_config(cwd).await?);
    let secrets: KnownSecrets = {
        let config = config.clone();
        Arc::new(move || config_secrets(&config.get()))
    };
    let origins = Arc::new(LineOrigins::of_process());
    let cards: Arc<dyn SkillCardStorage> = Arc::new(SkillCardStore::default());
    let atlas = Arc::new(Atlas::new(cwd, root.as_deref())?);
    let memory = ProjectMemory::open(cwd, secrets.clone())?;
    let checkpoints = CheckpointStore::new(cwd, None);
    let trust = Live::new(project_trust(cwd, root.as_deref())?);
    let is_trusted = trust.get() == ProjectTrust::Trusted;
    set_git_trust(cwd, is_trusted).await;
    if root.is_some() {
        // A repository that cannot be written to is still one to work in.
        let _ = exclude_state(cwd);
    }
    let first = config.get();
    // Memory and checkpoints that cannot be read now say so when they are used.
    let (hydrated, _, skills, rules, _, (), has_remote) = tokio::join!(
        hydrate_models((*first).clone(), cwd),
        memory.list(),
        discover_app_skills(
            cwd,
            &first.skills,
            skill_root(root.as_deref()),
            cards.clone()
        ),
        authority(cwd, &first, is_lines_home(), &origins),
        checkpoints.init(),
        open_chatgpt(cwd),
        remote_of(root.clone()),
    );
    config.set(Arc::new(hydrated));

    let writes = Serializer::new();
    let remember = remember(cwd.to_owned(), config.clone(), writes.clone());
    let permissions = Arc::new(RuleEngine::new(rules?, None, Some(remember)));
    let host = Arc::new(AppHost {
        cwd: cwd.to_owned(),
        config: config.clone(),
        provider: Live::new(configured(config.get(), make.clone()).await?),
        link: Link::default(),
    });
    let servers = Arc::new(ExtensionRuntime::new(cwd, Arc::new(ShellWords)));
    let modules = Arc::new(ModuleService::new(ModuleServiceOptions {
        host: host.clone(),
        trusted: {
            let trust = trust.clone();
            Arc::new(move || trust.get() == ProjectTrust::Trusted)
        },
        servers: servers.clone(),
        services: fl_hooks::services_factory(),
    }));
    let logs = Arc::new(storage(cwd, secrets.clone(), &modules));
    let models = {
        let config = config.clone();
        SessionModels::new(logs.clone(), Arc::new(move || config.get()))
    };
    let factory = Arc::new(ChatFactory {
        link: host.link.clone(),
        config: config.clone(),
        logs: logs.clone(),
    });
    let pool: Arc<dyn SessionPool> = Arc::new(Pool::new(factory, Some(atlas.clone())));

    let activations = SkillActivations::default();
    let active = active_skills(&skills, is_trusted);
    let extensions =
        Live::new(deferred_extensions(skills, activations.clone(), None).with_skills(active, true));
    let skill_service = Arc::new(SkillService::new(SkillServicePorts {
        cwd: cwd.to_owned(),
        access: Arc::new(SkillPorts {
            config: config.clone(),
            extensions: extensions.clone(),
            permissions: permissions.clone(),
            make: make.clone(),
            pool: pool.clone(),
        }),
        models: Arc::new(models.clone()),
        logs: logs.clone(),
        cards: cards.clone(),
        activations: activations.clone(),
    }));
    let find_skills = skill_service.finder();
    let connect = async {
        if is_trusted {
            let connected = create_extensions(
                cwd,
                config.get(),
                servers.options(),
                activations.clone(),
                Some(find_skills.clone()),
                skill_root(root.as_deref()),
                cards.clone(),
            );
            extensions.set(connected.await);
        }
    };
    let no_abort = Abort::new();
    let (dictionary, (), prepared, caps) = tokio::join!(
        ProjectDictionary::open(cwd, memory.clone(), secrets),
        connect,
        modules.runtime().prepare_project(&no_abort),
        LedCaps::load(cwd, cap_engine(permissions.clone())),
    );
    prepared?;

    let current = config.get();
    let shell = Arc::new(ShellSnapshots::new(
        cwd,
        checkpoints.clone(),
        root.is_some(),
    ));
    shell.configure(&current);
    let pruning = {
        let (store, config) = (checkpoints.clone(), current.clone());
        // Old checkpoints only take space; the next start tries again.
        let prune = async move { drop(prune_checkpoints(&store, &config).await) };
        task::spawn("checkpoint pruning", Box::pin(prune))
    };
    let terminal = {
        let config = config.clone();
        let settings = Arc::new(move || user_terminal_settings(&config.get()));
        Arc::new(IdeTerminal::new(cwd.to_owned(), settings))
    };
    let state = Arc::new(ChatSettings {
        cwd: cwd.to_owned(),
        project_root: root.clone(),
        trust,
        provider: host.provider.clone(),
        tools: Live::new(Registry::new(
            Vec::new(),
            RegistryOptions::new(tool_limits(&current)),
        )),
        subagents: Live::new(None),
        prompt: Live::new(Arc::new(SystemPrompt::default())),
        boundary: Live::new(boundary(&current, cwd)),
        stability: Arc::new(Mutex::new(PromptStability::new(None))),
        translation: Translation::new(make.clone(), translator_maker()),
        read_tool: read_tool_maker(),
        make,
        models,
        logs,
        modules,
        servers,
        skills: skill_service,
        activations,
        permissions,
        caps: caps?,
        memory,
        dictionary,
        checkpoints,
        shell,
        terminal,
        commands: Arc::new(SlashCommands {
            cwd: cwd.to_owned(),
            has_project: root.is_some(),
            config: config.clone(),
            extensions: extensions.clone(),
        }),
        config,
        pool,
    });
    Ok(Opened {
        state,
        registry,
        host,
        origins,
        atlas,
        extensions,
        cards,
        find_skills,
        writes,
        pruning,
        has_remote,
    })
}
