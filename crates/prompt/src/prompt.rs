//! Assembles the system prompt of a session and records what went into it.

mod parts;
mod stamp;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::{BoxFuture, Result};
use fl_context::prompt_budget::FitText;
use fl_context::{
    InstructionBundle, InstructionLocations, PromptBudgetResult, load_instructions, prefix_hash,
    prompt_budget, split_system_parts,
};
use fl_events::event::RunRole;
use fl_events::prompt_stamp::HarnessArchetype;
use fl_events::provider::ToolSchema;
use fl_ports::{CodeSymbols, PromptTextPart};

use crate::git_context::{collect_git_snapshot, format_git_snapshot};
use crate::repo_map::startup_repo_map;

pub use parts::{configured_budget, prompt_version};
pub use stamp::prompt_stamp;

/// A part another feature adds to the prompt.
#[derive(Clone, Default)]
pub struct PromptSection {
    pub id: Option<String>,
    pub text: String,
    pub required: bool,
    /// Set on a section that is shortened when space runs out, and never left out.
    pub fit: Option<FitText>,
    /// An open chat keeps the text it started with.
    pub session_frozen: bool,
}

impl From<String> for PromptSection {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

/// The shape the final answer takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseFormat {
    Summary,
    /// Child roles return their declared schema without the HTML kit.
    Structured,
    Plain,
}

/// What a prompt is built for.
#[derive(Clone, Default)]
pub struct BuildPromptOptions {
    /// `None` is the working directory; `Some(None)` turns project instructions off.
    pub project_root: Option<Option<PathBuf>>,
    pub role: Option<RunRole>,
    pub read_only_memory: bool,
    pub sections: Vec<PromptSection>,
    pub tools: Option<Vec<ToolSchema>>,
    pub response_format: Option<ResponseFormat>,
    /// A run without the desktop UI: no UI directives.
    pub headless: bool,
    /// Benchmark preset: the minimal prompt of the archetype.
    pub benchmark: bool,
    pub archetype: Option<HarnessArchetype>,
    /// Puts a map of the workspace into the cached prefix.
    pub repo_map: bool,
    /// Lists declarations in the map; without it the map names files only.
    pub symbols: Option<Arc<dyn CodeSymbols>>,
    /// Takes the last git snapshot of the workspace instead of running git again.
    pub reuse_git: bool,
    pub max_prompt_tokens: Option<u64>,
    pub instructions: InstructionLocations,
}

/// A system prompt with its versions.
#[derive(Debug, Clone)]
pub struct BuiltPrompt {
    pub system: String,
    /// The cache-stable start.
    pub system_static: String,
    /// The end that changes from session to session: folder, date, git.
    pub system_dynamic: String,
    pub system_parts: Vec<PromptTextPart>,
    /// Version of the whole text; edits of white space keep it.
    pub version: String,
    /// Version of the base prompt alone, the same for every project.
    pub base: String,
    /// Hash of everything the model gets before the first message.
    pub hash: String,
    pub instructions: InstructionBundle,
    pub budget: PromptBudgetResult,
}

/// Builds the prompt of a session that works in `cwd`.
pub fn build_prompt(
    cwd: &Path,
    options: BuildPromptOptions,
) -> BoxFuture<'static, Result<BuiltPrompt>> {
    let cwd = cwd.to_owned();
    Box::pin(async move {
        let base = parts::Base::of(&options);
        let projectless = matches!(options.project_root, Some(None));
        let root = match &options.project_root {
            Some(Some(root)) => root.clone(),
            _ => cwd.clone(),
        };
        let mut locations = options.instructions.clone();
        if projectless {
            locations.project = Some(Vec::new());
            locations.local = Some(Vec::new());
            locations.nested = Some(false);
        }
        let git = async {
            match projectless {
                true => None,
                false => collect_git_snapshot(&cwd, options.reuse_git).await,
            }
        };
        let repo_map = async {
            match options.repo_map && !projectless {
                true => {
                    let symbols = options.symbols.clone();
                    startup_repo_map(&cwd, symbols, fl_base::time::now_ms()).await
                }
                false => None,
            }
        };
        let (instructions, git, repo_map) =
            tokio::join!(load_instructions(&root, locations), git, repo_map);
        let instructions = instructions?;
        let schemas = match &options.tools {
            Some(tools) => parts::schemas_text(tools)?,
            None => String::new(),
        };
        let parts = parts::assemble(
            &cwd,
            &options,
            &schemas,
            &base,
            &instructions,
            git.map(|git| format_git_snapshot(&git)),
            repo_map,
        );
        let cap = options.max_prompt_tokens.unwrap_or_else(configured_budget);
        let budget = prompt_budget(&parts, Some(cap), None);
        let split = split_system_parts(&budget.text, &budget.blocks);
        Ok(BuiltPrompt {
            system: budget.text.clone(),
            system_static: split.static_text,
            system_dynamic: split.dynamic_text,
            system_parts: budget.blocks.clone(),
            version: prompt_version(&budget.text),
            base: parts::base_version(&base.text),
            hash: prefix_hash(&budget.text, &schemas),
            instructions,
            budget,
        })
    })
}
