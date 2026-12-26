//! The system prompt of the project.

use std::sync::Arc;

use fl_agent_services::{SystemPrompt, SystemPromptInput, system_prompt};
use fl_base::Result;
use fl_config::HarnessConfig;
use fl_mcp_host::AppExtensions;
use fl_ports::ToolRegistry;
use fl_prompt::PromptSection;
use std::path::{Path, PathBuf};

use crate::ports::code_symbols::SourceSymbols;

/// The parts of the prompt that skills and servers bring.
pub(crate) fn sections(extensions: &AppExtensions) -> Vec<PromptSection> {
    let of = |section: &fl_mcp_host::ExtensionSection| PromptSection {
        id: Some(section.id.to_owned()),
        text: section.text.clone(),
        fit: Some(section.fit.clone()),
        ..PromptSection::default()
    };
    extensions.sections.iter().map(of).collect()
}

/// What the prompt of a project folder is built from.
pub(crate) struct Project<'a> {
    pub cwd: &'a Path,
    pub root: Option<PathBuf>,
    pub config: Arc<HarnessConfig>,
    pub extensions: &'a AppExtensions,
    pub tools: Arc<dyn ToolRegistry>,
}

impl Project<'_> {
    /// `reuse_git` takes the last git snapshot; `repo_map` off leaves the map of the code out.
    pub async fn prompt(&self, reuse_git: bool, repo_map: Option<bool>) -> Result<SystemPrompt> {
        system_prompt(SystemPromptInput {
            sections: sections(self.extensions),
            project_root: Some(self.root.clone()),
            symbols: Some(Arc::new(SourceSymbols)),
            reuse_git,
            repo_map,
            ..SystemPromptInput::new(self.cwd.to_owned(), self.config.clone(), self.tools.clone())
        })
        .await
    }
}
