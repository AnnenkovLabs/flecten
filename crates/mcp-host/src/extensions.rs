//! The skills and MCP servers of a session: their tools and their parts of the prompt.

use std::path::Path;
use std::sync::Arc;

use fl_base::BoxFuture;
use fl_config::{HarnessConfig, SkillsConfig};
use fl_context::prompt_budget::FitText;
use fl_mcp::{
    McpInstructions, McpServers, McpSessionOptions, McpSessionRuntime, connect_mcp_servers,
    fit_mcp_instructions, render_mcp_instructions,
};
use fl_ports::{SkillCardStorage, Tool};
use fl_skills::{
    DiscoverOptions, ProjectRoot, SkillActivations, SkillDiscovery, SkillFinder, SkillSource,
    SkillTrust, create_skill_tool, discover_skills, fit_skill_catalog, render_skill_catalog,
    skill_moments,
};

/// Skills and server guidance: shortened when the prompt budget is short, never left out.
#[derive(Clone)]
pub struct ExtensionSection {
    /// `skills` or `mcp`.
    pub id: &'static str,
    pub text: String,
    pub fit: FitText,
}

#[derive(Clone)]
pub struct AppExtensions {
    pub tools: Vec<Arc<dyn Tool>>,
    pub sections: Vec<ExtensionSection>,
    pub skills: Arc<SkillDiscovery>,
    /// None until the folder is trusted.
    pub mcp: Option<McpSessionRuntime>,
    /// Outlives a rebuilt catalog.
    pub activations: SkillActivations,
    /// Lets a running agent describe a need instead of naming a skill.
    pub find_skills: Option<SkillFinder>,
}

/// The saved servers as a session takes them.
pub(crate) fn session_servers(config: &HarnessConfig) -> McpServers {
    let servers = config.mcp.servers.iter();
    // A server is plain data, which always serializes.
    servers
        .map(|(id, server)| (id.clone(), serde_json::to_value(server).unwrap_or_default()))
        .collect()
}

/// The skills of a folder, with the lines that say when to open them.
pub fn discover_app_skills(
    cwd: &Path,
    config: &SkillsConfig,
    project_root: ProjectRoot,
    cards: Arc<dyn SkillCardStorage>,
) -> BoxFuture<'static, SkillDiscovery> {
    let found = discover_skills(
        cwd,
        DiscoverOptions {
            project_root,
            home: None,
            sources: Some(config.sources.clone()),
            // The settings and the wire have their own copy of the same two words.
            trust: config.trust.as_ref().map(|all| {
                let same = |trust: &fl_config::SkillTrust| match trust {
                    fl_config::SkillTrust::Trusted => SkillTrust::Trusted,
                    fl_config::SkillTrust::Untrusted => SkillTrust::Untrusted,
                };
                all.iter()
                    .map(|(name, trust)| (name.clone(), same(trust)))
                    .collect()
            }),
            builtin: config.builtin.unwrap_or(true),
        },
    );
    Box::pin(async move {
        let mut discovery = found.await;
        discovery.moments = Some(skill_moments(&discovery.skills, cards.as_ref()).await);
        discovery
    })
}

/// Only the skills of the app in a folder that is not trusted.
pub fn active_skills(discovery: &SkillDiscovery, trusted: bool) -> SkillDiscovery {
    let mut active = discovery.clone();
    if !trusted {
        active
            .skills
            .retain(|skill| skill.source == SkillSource::Builtin);
    }
    active
}

/// Discovers the skills and connects the servers of the settings.
pub fn create_extensions(
    cwd: &Path,
    config: Arc<HarnessConfig>,
    options: McpSessionOptions,
    activations: SkillActivations,
    find_skills: Option<SkillFinder>,
    project_root: ProjectRoot,
    cards: Arc<dyn SkillCardStorage>,
) -> BoxFuture<'static, AppExtensions> {
    let skills = discover_app_skills(cwd, &config.skills, project_root, cards);
    let mcp = connect_mcp_servers(session_servers(&config), cwd, options);
    Box::pin(async move {
        let (skills, mcp) = tokio::join!(skills, mcp);
        let mut extensions = deferred_extensions(skills.clone(), activations, find_skills);
        extensions.mcp = Some(mcp);
        extensions.with_skills(skills, true)
    })
}

/// Extensions of a folder whose servers have not started.
pub fn deferred_extensions(
    skills: SkillDiscovery,
    activations: SkillActivations,
    find_skills: Option<SkillFinder>,
) -> AppExtensions {
    AppExtensions {
        tools: Vec::new(),
        sections: Vec::new(),
        skills: Arc::new(skills),
        mcp: None,
        activations,
        find_skills,
    }
}

fn mcp_section(entries: Vec<McpInstructions>) -> Option<ExtensionSection> {
    let text = render_mcp_instructions(&entries)?;
    let fit: FitText = Arc::new(move |chars| fit_mcp_instructions(&entries, chars));
    Some(ExtensionSection {
        id: "mcp",
        text,
        fit,
    })
}

impl AppExtensions {
    /// Rebuilds the skill catalog and tool and keeps the live servers; `active` false leaves the
    /// skills out.
    pub fn with_skills(mut self, skills: SkillDiscovery, active: bool) -> Self {
        let skills = Arc::new(skills);
        let list = Arc::new(skills.skills.clone());
        let tool = active
            .then(|| create_skill_tool(list, self.activations.clone(), self.find_skills.clone()))
            .flatten();
        let mcp = self.mcp.as_ref();
        self.tools = tool
            .into_iter()
            .chain(mcp.iter().flat_map(|mcp| mcp.tools()))
            .collect();
        let catalog = active
            .then(|| render_skill_catalog(&skills.skills, skills.moments.as_ref()))
            .flatten()
            .map(|text| {
                let found = skills.clone();
                let fit: FitText = Arc::new(move |chars| {
                    fit_skill_catalog(&found.skills, found.moments.as_ref(), chars)
                });
                ExtensionSection {
                    id: "skills",
                    text,
                    fit,
                }
            });
        let instructions = mcp.map(McpSessionRuntime::instructions).unwrap_or_default();
        self.sections = catalog
            .into_iter()
            .chain(mcp_section(instructions))
            .collect();
        self.skills = skills;
        self
    }

    /// Ends the servers.
    pub async fn dispose(&self) {
        if let Some(mcp) = &self.mcp {
            mcp.close().await;
        }
    }
}
