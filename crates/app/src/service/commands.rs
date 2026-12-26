//! Slash commands of the user and the project, and skills. The files are read at every call, so a
//! new command works without a restart.

use std::path::PathBuf;
use std::sync::Arc;

use fl_base::paths::home_dir;
use fl_base::{BoxFuture, Result};
use fl_config::HarnessConfig;
use fl_mcp_host::AppExtensions;
use fl_prompt::custom::{
    CommandDirectory, CommandScope, SlashEntry, SlashSkill, command_directories,
    expand_slash_prompt, load_custom_commands, slash_entries,
};

use crate::live::Live;

pub(crate) struct SlashCommands {
    pub cwd: PathBuf,
    /// Without a project only the commands of the user count.
    pub has_project: bool,
    pub config: Live<Arc<HarnessConfig>>,
    pub extensions: Live<AppExtensions>,
}

impl SlashCommands {
    fn directories(&self) -> Vec<CommandDirectory> {
        let config = self.config.get();
        let extra = config.commands.dirs.iter().map(|dir| CommandDirectory {
            dir: PathBuf::from(dir),
            scope: CommandScope::Project,
        });
        command_directories(&self.cwd, &home_dir())
            .into_iter()
            .chain(extra)
            .filter(|entry| self.has_project || entry.scope == CommandScope::User)
            .collect()
    }

    /// The slash menu.
    pub fn list(&self) -> BoxFuture<'static, Vec<SlashEntry>> {
        let commands = load_custom_commands(self.directories());
        let discovery = self.extensions.get().skills;
        Box::pin(async move {
            let skills: Vec<SlashSkill> = discovery
                .skills
                .iter()
                .map(|skill| SlashSkill {
                    name: skill.name.clone(),
                    description: skill.description.clone(),
                    argument_hint: skill.argument_hint.clone(),
                })
                .collect();
            slash_entries(&commands.await, &skills)
        })
    }

    /// The prompt the model gets for a slash command; any other prompt stays as it is.
    pub fn expand(&self, prompt: String) -> BoxFuture<'static, Result<String>> {
        if !prompt.starts_with('/') {
            return Box::pin(async { Ok(prompt) });
        }
        let commands = load_custom_commands(self.directories());
        let discovery = self.extensions.get().skills;
        Box::pin(async move {
            let names: Vec<String> = discovery
                .skills
                .iter()
                .map(|skill| skill.name.clone())
                .collect();
            Ok(expand_slash_prompt(&prompt, &commands.await, &names))
        })
    }
}
