//! The tools of a chat: those of the harness, of the project and of its modules.

use std::sync::Arc;

use fl_agent_tools::{AgentHost, agent_tools};
use fl_base::Result;
use fl_browser::{BrowserService, browser_tools};
use fl_config::{HarnessConfig, input_modalities};
use fl_diagnostics::PostWriteChecks;
use fl_mcp_host::AppExtensions;
use fl_orchestration::ChatService;
use fl_ports::{AtlasAccess, PullReads, PullRequests, Tool, ToolRegistry};
use fl_proto::vision::accepts_images;
use fl_provider_runtime::{resize_encoded_image, resolve_api_key};
use fl_skills::skill_tool_policy;
use fl_tools_edit::{apply_patch_tool, edit_tool};
use fl_tools_fs::{glob_tool, grep_tool, notebook_edit_tool, read_tool, write_tool};
use fl_tools_session::{
    Registry, RegistryOptions, ask_tool, atlas_tool, chats_tool, done_tool, generate_image_tool,
    github_tool, lsp_tool, memory_tool, task_tool, todo_tool,
};
use fl_tools_shell::{bash_tool, batch_exec_tool, jobs_tool, terminal_tool};
use fl_tools_web::{web_fetch_tool, web_search_tool};

/// Pull requests of a project, for the `github` tool.
pub(crate) type Pulls = (Arc<dyn PullRequests>, Arc<dyn PullReads>);

/// What the catalog of tools is made from beside the settings.
pub(crate) struct ToolSources {
    pub atlas: Arc<dyn AtlasAccess>,
    /// Only for a project with a remote.
    pub pulls: Option<Pulls>,
    /// Only where a person can open the chats that this chat leads.
    pub chats: Option<Arc<ChatService>>,
    pub host: Option<Arc<AgentHost>>,
    pub browser: Arc<BrowserService>,
    pub module: Arc<dyn Tool>,
}

/// The tools of the harness in the order the model sees them. `read` and what follows the built-in
/// ones depend on the settings.
pub(crate) struct ToolCatalog {
    before_read: Vec<Arc<dyn Tool>>,
    after_read: Vec<Arc<dyn Tool>>,
    chats: Option<Arc<ChatService>>,
    agent: Vec<Arc<dyn Tool>>,
    browser: Vec<Arc<dyn Tool>>,
    module: Arc<dyn Tool>,
}

impl ToolCatalog {
    pub fn new(sources: ToolSources) -> Result<Self> {
        let checks = Arc::new(PostWriteChecks);
        let (edit, patch) = (edit_tool(checks.clone()), apply_patch_tool(checks.clone()));
        let (write, lsp) = (write_tool(checks), lsp_tool());
        let (grep, glob) = (grep_tool(), glob_tool());
        let scripts = batch_exec_tool(vec![
            read_tool(false),
            fl_tools_fs::media_read_tool(),
            grep.clone(),
            glob.clone(),
            edit.clone(),
            write.clone(),
            patch.clone(),
            lsp.clone(),
        ]);
        let browser = browser_tools(&sources.browser, write.clone())?;
        let github = sources
            .pulls
            .map(|(pulls, reads)| github_tool(pulls, reads));
        Ok(Self {
            before_read: [scripts, atlas_tool(sources.atlas)]
                .into_iter()
                .chain(github)
                .chain([memory_tool()])
                .collect(),
            after_read: vec![
                grep,
                glob,
                lsp,
                edit,
                patch,
                write,
                notebook_edit_tool(),
                todo_tool(),
                task_tool(),
                ask_tool(),
                web_fetch_tool()?,
                web_search_tool()?,
                bash_tool(),
                jobs_tool(),
                terminal_tool(),
                done_tool(true),
            ],
            chats: sources.chats,
            agent: sources
                .host
                .map_or(Ok(Vec::new()), |host| agent_tools(&host))?,
            browser,
            module: sources.module,
        })
    }

    /// The registry for these settings and extensions.
    pub fn registry(
        &self,
        config: &Arc<HarnessConfig>,
        extensions: &AppExtensions,
    ) -> Arc<dyn ToolRegistry> {
        let sees_images = accepts_images(input_modalities(config).as_deref());
        let chats = self.chats.clone().map(|chats| chats_tool(chats, config));
        let image = generate_image_tool(
            config.clone(),
            Arc::new(resolve_api_key),
            Arc::new(resize_encoded_image),
        );
        let tools = self
            .before_read
            .iter()
            .cloned()
            .chain([read_tool(!sees_images), fl_tools_fs::media_read_tool()])
            .chain(self.after_read.iter().cloned())
            .chain(chats)
            .chain(image)
            .chain(self.agent.iter().cloned())
            .chain(self.browser.iter().cloned())
            .chain(extensions.tools.iter().cloned())
            .chain([self.module.clone()]);
        let skills = Arc::new(extensions.skills.skills.clone());
        let allowed = skill_tool_policy(
            extensions.activations.clone(),
            Some(Arc::new(move || skills.clone())),
        );
        let options = RegistryOptions {
            deferred: true,
            authorize: Some(Arc::new(move |tool, context| {
                allowed(&tool.spec().name, context)
            })),
            ..RegistryOptions::new(fl_agent_services::tool_limits(config))
        };
        Registry::new(tools.collect(), options)
    }
}
