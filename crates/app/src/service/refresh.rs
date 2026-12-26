//! Brings servers, skills, tools and the prompt up to date in every open chat.

use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};

use fl_base::{Abort, BoxFuture, Result, task};
use fl_conversation::ChildAgents;
use fl_delegation::subagents::SubagentRegistry;
use fl_mcp_host::{AppExtensions, active_skills, create_extensions, discover_app_skills};
use fl_skills::ProjectRoot;
use serde_json::Value;

use super::AppService;
use super::prompt::Project;
use super::session_options::ChatSettings;

impl AppService {
    fn connect(&self) -> BoxFuture<'static, AppExtensions> {
        create_extensions(
            self.cwd(),
            self.config(),
            self.servers().options(),
            self.state.activations.clone(),
            Some(self.find_skills.clone()),
            skill_root(self.project_root()),
            self.cards.clone(),
        )
    }

    async fn refresh_state(&self, explicit: bool, target: Option<String>) -> Result<()> {
        let state = &self.state;
        self.repo_map_ready.store(true, Ordering::Release);
        self.modules()
            .runtime()
            .prepare_project(&Abort::new())
            .await?;
        if state.trusted() && !self.servers().apply().await {
            self.extensions.get().dispose().await;
            self.extensions.set(self.connect().await);
        }
        let config = self.config();
        let discovery = discover_app_skills(
            self.cwd(),
            &config.skills,
            skill_root(self.project_root()),
            self.cards.clone(),
        )
        .await;
        let skills = active_skills(&discovery, state.trusted());
        self.extensions
            .set(self.extensions.get().with_skills(skills, true));
        let extensions = self.extensions.get();
        let tools = self.catalog.registry(&config, &extensions);
        state.tools.set(tools);
        self.roles.set(read_subagents(state, &self.children).await?);
        let tools = state.tools.get();
        let reuse_git = self.stability().frozen(target.as_deref());
        let project = Project {
            cwd: self.cwd(),
            root: state.project_root.clone(),
            config,
            extensions: &extensions,
            tools: tools.clone(),
        };
        let mut prompt = Arc::new(project.prompt(reuse_git, None).await?);
        state.prompt.set(prompt.clone());
        let force = self
            .stability()
            .begin_refresh(&prompt, tools.as_ref(), explicit);
        if force && reuse_git {
            prompt = Arc::new(project.prompt(false, None).await?);
            state.prompt.set(prompt.clone());
        }
        let state = state.clone();
        self.pool.update(Arc::new(move |id, options| {
            state.refresh(id, options, &prompt, force)
        }));
        Ok(())
    }

    /// Waits for a refresh in progress and then runs one. `target` is the chat that is about to
    /// run; with `explicit` every open chat takes the new prompt.
    pub(crate) async fn refresh(
        self: &Arc<Self>,
        explicit: bool,
        target: Option<String>,
    ) -> Result<()> {
        let app = self.clone();
        let work = Box::pin(async move { app.refresh_state(explicit, target).await });
        self.refreshes.run("refresh", work, &Abort::new()).await
    }

    /// Reads the skills again and gives the list for the settings screen.
    pub(crate) async fn reload_skills(self: &Arc<Self>) -> Result<Value> {
        self.refresh(false, None).await?;
        self.servers().skills()
    }

    pub(super) fn stability(
        &self,
    ) -> std::sync::MutexGuard<'_, fl_agent_services::PromptStability> {
        self.state
            .stability
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Reads the definitions of subagents again: the runner of the chats and the types in the tool
/// `task` follow them.
pub(super) async fn read_subagents(
    state: &ChatSettings,
    children: &Arc<ChildAgents>,
) -> Result<Arc<SubagentRegistry>> {
    let children = children.clone();
    let read = move || children.subagents();
    let subagents = task::blocking("subagents", Box::new(read)).await?;
    state.tools.set(subagents.tools);
    state.subagents.set(Some(subagents.runtime.factory));
    Ok(subagents.runtime.registry)
}

/// Where skills of the project are looked for.
pub(super) fn skill_root(project: Option<&std::path::Path>) -> ProjectRoot {
    project.map_or(ProjectRoot::None, |root| ProjectRoot::At(root.to_owned()))
}
