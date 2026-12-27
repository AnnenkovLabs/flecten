//! The large parts of an open project, each made from its settings and stores.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_agent_services::{
    ChildRuntime, ConfigSource, SmallTasks, Translation, has_configured_hooks,
};
use fl_app_config::config_secrets;
use fl_base::{BoxFuture, Result};
use fl_config::HarnessConfig;
use fl_conversation::{ChatParts, ChildAgents};
use fl_daemon_core::ProfileDaemon;
use fl_events::hooks::HookDefinitions;
use fl_hooks::configured_hooks;
use fl_lines::LinesRuntime;
use fl_lines_github::GitHub;
use fl_orchestration::{CapEngine, ChatDeps, ChatService};
use fl_policy::{DEFAULT_DESTRUCTIVE_RULES, DestructiveReach, RuleEngine, RuleEngineOptions};
use fl_ports::{DaemonLink, PermissionEngine, SessionOptions};
use fl_review::{ReviewConfig, ReviewDeps, ReviewService};
use fl_session::{AttachmentRequest, SessionParts, Sessions, session_attachments};
use fl_session_host::{AttachmentSource, PrepareAttachments};
use fl_store::attachments::{load_session_media, save_media_with_limit};
use fl_tools_session::{Registry, RegistryOptions};
use fl_twin_agent::{ProjectTwin, TwinDeps, TwinToolSet, create_twin};
use fl_workspace::{GitServiceOptions, git_runtime};

use super::models::{Binder, translator_maker};
use super::open::Opened;
use super::options::AppOptions;
use super::session_options::ChatSettings;
use super::{Home, SourceControl};
use crate::ports::code_travel::Travel;
use crate::profile::profile;

pub(super) fn settings(state: &ChatSettings) -> ConfigSource {
    let config = state.config.clone();
    Arc::new(move || config.get())
}

pub(super) fn trusted(state: &Arc<ChatSettings>) -> Arc<dyn Fn() -> bool + Send + Sync> {
    let trust = state.trust.clone();
    Arc::new(move || trust.get() == fl_base::paths::ProjectTrust::Trusted)
}

pub(super) fn child_agents(state: &Arc<ChatSettings>, parts: &SessionParts) -> ChildAgents {
    let (provider, tools) = (state.provider.clone(), state.tools.clone());
    let (shell, boundary) = (state.shell.clone(), state.boundary.clone());
    let (save, load) = (state.cwd.clone(), state.cwd.clone());
    ChildAgents::new(ChildRuntime {
        cwd: state.cwd.clone(),
        project_root: Some(state.project_root.clone()),
        config: settings(state),
        provider: Arc::new(move || provider.get().provider),
        make_provider: state.make.clone(),
        read_tool: state.read_tool.clone(),
        tools: Arc::new(move || tools.get()),
        trusted: trusted(state),
        hooks: Arc::new(|config: &HarnessConfig| {
            if has_configured_hooks(&config.hooks) {
                configured_hooks(&config.hooks)
            } else {
                HookDefinitions::default()
            }
        }),
        dictionary: Some(state.dictionary.clone()),
        modules: Some(Arc::new(state.modules.runtime().clone())),
        memory: Some(state.memory.clone()),
        checkpoints: Arc::new(state.checkpoints.clone()),
        shell_checkpoints: Arc::new(move || shell.service().map(|service| service as _)),
        boundary: Arc::new(move || boundary.get()),
        save_media: Arc::new(move |id, parts, limit| {
            save_media_with_limit(&save, &id, parts, limit)
        }),
        load_media: Arc::new(move |id, media| load_session_media(&load, &id, media)),
        parts: parts.clone(),
        translation: Translation::new(state.make.clone(), translator_maker()),
    })
}

pub(super) fn review(state: &Arc<ChatSettings>, children: &ChildAgents) -> ReviewService {
    let config = state.config.clone();
    ReviewService::new(ReviewDeps {
        cwd: state.cwd.clone(),
        config: Arc::new(move || {
            let config = config.get();
            ReviewConfig {
                provider: config.provider.clone(),
                model: config.model.clone(),
                max_concurrent: config.sessions.max_concurrent,
            }
        }),
        run_child: children.runner(),
        sessions: state.logs.clone(),
    })
}

pub(super) fn twin(
    state: &Arc<ChatSettings>,
    parts: &SessionParts,
) -> BoxFuture<'static, ProjectTwin> {
    let provider = state.provider.clone();
    create_twin(
        &state.cwd,
        TwinDeps {
            config: settings(state),
            provider: Arc::new(move || provider.get().provider),
            make_provider: state.make.clone(),
            tools: TwinToolSet {
                bash: fl_tools_shell::bash_tool(),
                read: fl_tools_fs::read_tool(false),
                media_read: fl_tools_fs::media_read_tool(),
                grep: fl_tools_fs::grep_tool(),
                glob: fl_tools_fs::glob_tool(),
            },
            parts: parts.clone(),
        },
    )
}

pub(super) fn source_control(
    state: &Arc<ChatSettings>,
    names: &Arc<SmallTasks>,
    root: &Path,
) -> SourceControl {
    let config = state.config.clone();
    let (git, pulls) = git_runtime(GitServiceOptions {
        project: root.to_owned(),
        pool: state.pool.clone(),
        trusted: trusted(state),
        sandbox_root: Arc::new(move || {
            let sandboxes = config.get().sandboxes.clone();
            sandboxes?.root.map(PathBuf::from)
        }),
        generate: names.clone(),
    });
    SourceControl { git, pulls }
}

pub(super) fn led_chats(
    state: &Arc<ChatSettings>,
    names: &Arc<SmallTasks>,
    source: Option<&SourceControl>,
) -> ChatService {
    let git = source.map(|source| source.git.clone());
    ChatService::new(ChatDeps {
        cwd: state.cwd.clone(),
        config: settings(state),
        pool: state.pool.clone(),
        logs: state.logs.clone(),
        models: Arc::new(state.models.clone()),
        names: names.clone(),
        trusted: trusted(state),
        git_changed: git.map(|git| Arc::new(move |cwd: &Path| git.changed(cwd)) as _),
        caps: state.caps.clone(),
        code: Arc::new(Travel),
        daemon: profile()
            .map(|profile| Arc::new(ProfileDaemon::new(profile)) as Arc<dyn DaemonLink>),
    })
}

/// Engines for led chats, which never allow more than that of the project.
pub(super) fn cap_engine(base: Arc<RuleEngine>) -> CapEngine {
    Arc::new(move |rules, destructive| -> Arc<dyn PermissionEngine> {
        let cap = RuleEngineOptions {
            rules,
            destructive: Some(destructive),
            ..RuleEngineOptions::default()
        };
        Arc::new(RuleEngine::new(cap, Some(base.clone()), None))
    })
}

/// Loads the attachments of a message for the model its chat has now.
pub(super) fn attachments(state: &Arc<ChatSettings>) -> PrepareAttachments {
    let state = state.clone();
    Arc::new(move |id, source| {
        let options = state.options(Some(&id));
        let request = match source {
            AttachmentSource::Saved(snapshot) => AttachmentRequest {
                paths: Vec::new(),
                snapshot: Some(snapshot),
                strict: true,
                inline_source: None,
            },
            AttachmentSource::Files {
                paths,
                text,
                images,
            } => AttachmentRequest {
                paths: paths
                    .iter()
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect(),
                snapshot: None,
                strict: true,
                inline_source: (!images.is_empty()).then_some((text, images)),
            },
        };
        Box::pin(async move { Ok(session_attachments(request, &id, &options).await?.snapshot) })
    })
}

pub(super) fn lines_home(options: &AppOptions, opened: &Opened, parts: &ChatParts) -> Result<Home> {
    let state = &opened.state;
    let (chats, link) = (state.clone(), opened.host.link.clone());
    let home = profile()
        .or_else(|| state.cwd.parent().map(Path::to_owned))
        .unwrap_or_default();
    let runtime = LinesRuntime::new(fl_lines::Options {
        cwd: state.cwd.clone(),
        atlas: opened.atlas.clone(),
        pool: state.pool.clone(),
        logs: state.logs.clone(),
        config: settings(state),
        session_options: Arc::new(move |id: &str| SessionOptions {
            session_id: Some(id.to_owned()),
            ..chats.options(Some(id))
        }),
        change: Arc::new(move |settings| {
            let link = link.clone();
            Box::pin(async move {
                let change = move |config: &HarnessConfig| {
                    Ok(HarnessConfig {
                        lines: Some(settings),
                        ..config.clone()
                    })
                };
                link.need()?.commit(Box::new(change), Vec::new()).await
            })
        }),
        daemon: Arc::new(ProfileDaemon::new(home)),
        sessions: Arc::new(Sessions::new(parts.session.clone())),
        registry: Arc::new(|tools, limits, authorize| {
            Registry::new(
                tools,
                RegistryOptions {
                    authorize: Some(Arc::new(move |tool, context| {
                        authorize(&tool.spec().name, context)
                    })),
                    ..RegistryOptions::new(limits)
                },
            )
        }),
        models: Arc::new(Binder(state.make.clone())),
        modules: Arc::new(state.modules.runtime().catalog().clone()),
        secrets: Arc::new(config_secrets),
        stays_inside: Arc::new(|id| {
            DEFAULT_DESTRUCTIVE_RULES
                .iter()
                .any(|rule| rule.id == id && matches!(rule.reach, DestructiveReach::Workspace))
        }),
        emit: options.lines.changed.clone(),
        push: options.lines.push.clone(),
    })?;
    let github = GitHub::new(&runtime)?;
    runtime.connect_github(Arc::new(github.clone()));
    Ok(Home { runtime, github })
}
